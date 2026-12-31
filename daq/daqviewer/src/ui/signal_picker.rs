use crate::{action, model};
use std::collections::{BTreeMap, HashMap, HashSet};

const MAX_RESULTS: usize = 200;
const MIN_SEARCH_WIDTH: f32 = 80.0;
const POPUP_WIDTH: f32 = 260.0;
const POPUP_MAX_HEIGHT: f32 = 260.0;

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
pub fn collect_active_signals(viewer: &model::ViewerModel) -> Vec<SignalCandidate> {
    collect_signals(&viewer.active_partitions(), &viewer.query_engine.superdbcs)
}

pub fn collect_signals(
    partitions: &[daqcore::query::PartitionDescriptor],
    superdbcs: &HashMap<String, daqcore::superdbc::database::Database>,
) -> Vec<SignalCandidate> {
    let mut hashes = HashSet::new();
    let mut databases = Vec::new();

    for part in partitions {
        if let Some(db) = superdbcs.get(&part.superdbc_hash)
            && hashes.insert(part.superdbc_hash.as_str())
        {
            databases.push(db);
        }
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

pub struct SignalPicker {
    query: String,
    matcher: nucleo_matcher::Matcher,
}

impl Default for SignalPicker {
    fn default() -> Self {
        Self {
            query: String::new(),
            matcher: nucleo_matcher::Matcher::new(nucleo_matcher::Config::DEFAULT),
        }
    }
}

impl SignalPicker {
    pub fn clear(&mut self) {
        self.query.clear();
    }

    pub fn show_popup(
        &mut self,
        ui: &egui::Ui,
        toggle_response: &egui::Response,
        id_salt: impl egui::AsIdSalt,
        partitions: &[daqcore::query::PartitionDescriptor],
        superdbcs: &HashMap<String, daqcore::superdbc::database::Database>,
    ) -> Option<action::ChannelSpec> {
        self.show_popup_filtered(ui, toggle_response, id_salt, partitions, superdbcs, false)
    }

    pub fn show_discrete_popup(
        &mut self,
        ui: &egui::Ui,
        toggle_response: &egui::Response,
        id_salt: impl egui::AsIdSalt,
        partitions: &[daqcore::query::PartitionDescriptor],
        superdbcs: &HashMap<String, daqcore::superdbc::database::Database>,
    ) -> Option<action::ChannelSpec> {
        self.show_popup_filtered(ui, toggle_response, id_salt, partitions, superdbcs, true)
    }

    fn show_popup_filtered(
        &mut self,
        ui: &egui::Ui,
        toggle_response: &egui::Response,
        id_salt: impl egui::AsIdSalt,
        partitions: &[daqcore::query::PartitionDescriptor],
        superdbcs: &HashMap<String, daqcore::superdbc::database::Database>,
        discrete_only: bool,
    ) -> Option<action::ChannelSpec> {
        let popup_id = ui.make_persistent_id(id_salt);
        let mut selected = None;
        egui::Popup::from_toggle_button_response(toggle_response)
            .id(popup_id)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(POPUP_WIDTH);
                ui.set_max_width(POPUP_WIDTH);
                ui.set_max_height(POPUP_MAX_HEIGHT);
                let mut candidates = collect_signals(partitions, superdbcs);
                if discrete_only {
                    candidates.retain(|cand| cand.is_discrete);
                }
                if let Some(candidate) = self.show(ui, popup_id.with("scroll"), &candidates) {
                    selected = Some(match candidate.canonical {
                        Some(canonical) => action::ChannelSpec::canonical(canonical),
                        None => action::ChannelSpec::raw(candidate.raw_name),
                    });
                    self.clear();
                    egui::Popup::close_id(ui.ctx(), popup_id);
                }
            });
        selected
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl egui::AsIdSalt,
        candidates: &[SignalCandidate],
    ) -> Option<SignalCandidate> {
        let search_response = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .desired_width(ui.available_width().max(MIN_SEARCH_WIDTH))
                .hint_text("Search msg.signal [unit]"),
        );

        let matches = self.filter_signals(candidates);

        let submit_top =
            search_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if submit_top && let Some(first) = matches.first() {
            return Some((*first).clone());
        }

        let visible = matches.len().min(MAX_RESULTS);
        let hidden = matches.len() - visible;
        if hidden > 0 {
            ui.label(
                egui::RichText::new(format!("{hidden} more signals"))
                    .italics()
                    .weak(),
            );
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

                for cand in &matches[..visible] {
                    let mut response = ui.add(egui::Button::new(cand.display_label()).wrap());
                    if let Some(canonical) = &cand.canonical {
                        response = response.on_hover_text(format!("canonical: {canonical}"));
                    }
                    if response.clicked() {
                        picked = Some((*cand).clone());
                    }
                }
            });

        picked
    }

    fn filter_signals<'a>(
        &mut self,
        candidates: &'a [SignalCandidate],
    ) -> Vec<&'a SignalCandidate> {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            let mut results: Vec<&SignalCandidate> = candidates.iter().collect();
            results.sort_by(|a, b| a.raw_name.cmp(&b.raw_name));
            return results;
        }

        let pattern = nucleo_matcher::pattern::Pattern::parse(
            trimmed,
            nucleo_matcher::pattern::CaseMatching::Ignore,
            nucleo_matcher::pattern::Normalization::Smart,
        );
        let items = candidates.iter().map(SearchEntry::new);

        pattern
            .match_list(items, &mut self.matcher)
            .into_iter()
            .map(|(entry, _)| entry.candidate)
            .collect()
    }
}

struct SearchEntry<'a> {
    candidate: &'a SignalCandidate,
    text: String,
}

impl<'a> SearchEntry<'a> {
    fn new(candidate: &'a SignalCandidate) -> Self {
        let text = match &candidate.canonical {
            Some(canonical) => format!("{} {}", candidate.display_label(), canonical),
            None => candidate.display_label(),
        };
        Self { candidate, text }
    }
}

impl AsRef<str> for SearchEntry<'_> {
    fn as_ref(&self) -> &str {
        &self.text
    }
}
