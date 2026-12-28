use crate::model;
use std::{
    collections::{BTreeMap, HashSet},
    hash,
};

const MAX_RESULTS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalCandidate {
    pub raw_name: String,
    pub unit: String,
    pub canonical: Option<String>,
    pub is_discrete: bool,
}

impl SignalCandidate {
    pub fn display_label(&self) -> String {
        if self.unit.is_empty() {
            self.raw_name.clone()
        } else {
            format!("{} [{}]", self.raw_name, self.unit)
        }
    }
}

/// Collect deduplicated bus-agnostic signals across the active day's loaded SuperDBCs.
/// Falls back to all loaded SuperDBCs when no active day partitions have a loaded database.
pub fn collect_active_signals(viewer: &model::ViewerModel) -> Vec<SignalCandidate> {
    let mut hashes = HashSet::new();
    let mut databases = Vec::new();

    for part in viewer.active_partitions() {
        if hashes.insert(part.superdbc_hash.clone())
            && let Some(db) = viewer.query_engine.superdbcs.get(&part.superdbc_hash)
        {
            databases.push(db);
        }
    }

    if databases.is_empty() {
        let mut fallback: Vec<_> = viewer.query_engine.superdbcs.iter().collect();
        fallback.sort_by_key(|(hash, _)| *hash);
        databases.extend(fallback.into_iter().map(|(_, db)| db));
    }

    let mut by_raw_name: BTreeMap<String, SignalCandidate> = BTreeMap::new();
    for db in databases {
        for message in db.messages() {
            for signal in message.signals() {
                let raw_name = format!("{}.{}", message.name(), signal.name());
                by_raw_name
                    .entry(raw_name.clone())
                    .or_insert_with(|| SignalCandidate {
                        raw_name,
                        unit: signal.unit().to_owned(),
                        canonical: signal.canonical().map(str::to_owned),
                        is_discrete: daqcore::ingest::states::is_discrete_signal(signal),
                    });
            }
        }
    }

    by_raw_name.into_values().collect()
}

#[derive(Clone, Debug, Default)]
pub struct SignalPicker {
    query: String,
}

impl SignalPicker {
    pub fn clear(&mut self) {
        self.query.clear();
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl hash::Hash,
        candidates: &[SignalCandidate],
    ) -> Option<SignalCandidate> {
        let search_response = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .desired_width(ui.available_width().max(80.0))
                .hint_text("Search msg.signal [unit]"),
        );

        let matches = filter_signals(candidates, &self.query);

        let submit_top =
            search_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if submit_top && let Some(first) = matches.first() {
            return Some((*first).clone());
        }

        let mut picked: Option<SignalCandidate> = None;
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if matches.is_empty() {
                    let message = if candidates.is_empty() {
                        "No signals loaded"
                    } else {
                        "No matching signals"
                    };
                    ui.label(egui::RichText::new(message).italics().weak());
                    return;
                }

                let visible = matches.len().min(MAX_RESULTS);
                let hidden = matches.len() - visible;

                for cand in &matches[..visible] {
                    let label = cand.display_label();
                    let hover = match &cand.canonical {
                        Some(canonical) => format!("{label}\ncanonical: {canonical}"),
                        None => label.clone(),
                    };
                    if ui
                        .add(egui::Button::new(label).wrap())
                        .on_hover_text(hover)
                        .clicked()
                    {
                        picked = Some((*cand).clone());
                    }
                }

                if hidden > 0 {
                    ui.label(
                        egui::RichText::new(format!("{hidden} more signals — refine search"))
                            .italics()
                            .weak(),
                    );
                }
            });

        picked
    }
}

fn filter_signals<'a>(candidates: &'a [SignalCandidate], query: &str) -> Vec<&'a SignalCandidate> {
    let normalized = query.trim().to_lowercase();
    let tokens: Vec<&str> = normalized.split_whitespace().collect();

    let mut results: Vec<&SignalCandidate> = candidates
        .iter()
        .filter(|cand| {
            if tokens.is_empty() {
                return true;
            }
            let haystack = format!(
                "{} {} {}",
                cand.raw_name,
                cand.unit,
                cand.canonical.as_deref().unwrap_or_default()
            )
            .to_lowercase();
            tokens.iter().all(|token| haystack.contains(token))
        })
        .collect();

    results.sort_by(|a, b| a.raw_name.cmp(&b.raw_name));
    results
}
