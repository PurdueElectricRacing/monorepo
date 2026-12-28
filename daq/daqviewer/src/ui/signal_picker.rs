use crate::{action, model};
use std::{
    collections::{BTreeMap, HashSet},
    hash,
};

pub const DEFAULT_MAX_RESULTS: usize = 200;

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

    pub fn to_channel_spec(&self) -> action::ChannelSpec {
        action::ChannelSpec::raw(self.raw_name.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalPickerOptions {
    pub prefer_discrete_when_empty: bool,
    pub max_results: usize,
}

impl Default for SignalPickerOptions {
    fn default() -> Self {
        Self {
            prefer_discrete_when_empty: false,
            max_results: DEFAULT_MAX_RESULTS,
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
        databases.extend(viewer.query_engine.superdbcs.values());
    }

    let mut by_raw_name: BTreeMap<String, SignalCandidate> = BTreeMap::new();
    for db in databases {
        for message in db.messages() {
            for signal in message.signals() {
                let raw_name = format!("{}.{}", message.name(), signal.name());
                let is_discrete =
                    signal.fault_priority().is_some() || signal.choices().next().is_some();
                let canonical = signal.canonical().map(str::to_owned);

                by_raw_name
                    .entry(raw_name.clone())
                    .and_modify(|existing| {
                        existing.is_discrete |= is_discrete;
                        if existing.unit.is_empty() && !signal.unit().is_empty() {
                            existing.unit = signal.unit().to_owned();
                        }
                        if existing.canonical.is_none() {
                            existing.canonical = canonical.clone();
                        }
                    })
                    .or_insert_with(|| SignalCandidate {
                        raw_name,
                        unit: signal.unit().to_owned(),
                        canonical,
                        is_discrete,
                    });
            }
        }
    }

    by_raw_name.into_values().collect()
}

/// Filter and rank signal candidates using case-insensitive multi-token substring and subsequence matching.
fn filter_and_rank_signals<'a>(
    candidates: &'a [SignalCandidate],
    query: &str,
    options: SignalPickerOptions,
) -> Vec<&'a SignalCandidate> {
    let normalized = query.trim().to_lowercase();
    let tokens: Vec<&str> = normalized
        .split_whitespace()
        .filter(|token| *token != "*")
        .collect();

    if tokens.is_empty() {
        let mut results: Vec<&SignalCandidate> = if options.prefer_discrete_when_empty {
            candidates.iter().filter(|cand| cand.is_discrete).collect()
        } else {
            candidates.iter().collect()
        };
        results.sort_by(|a, b| a.raw_name.cmp(&b.raw_name));
        results.truncate(options.max_results);
        return results;
    }

    let mut scored: Vec<(u32, &SignalCandidate)> = candidates
        .iter()
        .filter_map(|cand| score_candidate(cand, &tokens).map(|score| (score, cand)))
        .collect();

    scored.sort_by(|(score_a, cand_a), (score_b, cand_b)| {
        score_a
            .cmp(score_b)
            .then_with(|| cand_a.raw_name.cmp(&cand_b.raw_name))
    });
    scored.truncate(options.max_results);
    scored.into_iter().map(|(_, cand)| cand).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerOutcome {
    None,
    Cancelled,
    Picked(SignalCandidate),
}

pub fn show(
    ui: &mut egui::Ui,
    id_salt: impl hash::Hash,
    prompt: &str,
    allow_cancel: bool,
    query: &mut String,
    candidates: &[SignalCandidate],
    options: SignalPickerOptions,
) -> PickerOutcome {
    let mut cancelled = false;
    let mut search_response = None;

    ui.horizontal(|ui| {
        if allow_cancel && ui.button("Cancel").clicked() {
            cancelled = true;
        }
        if !prompt.is_empty() {
            ui.label(prompt);
        }
        let resp = ui.add(
            egui::TextEdit::singleline(query)
                .desired_width(ui.available_width().max(80.0))
                .hint_text("Search msg.signal [unit]"),
        );
        search_response = Some(resp);
    });

    if cancelled {
        return PickerOutcome::Cancelled;
    }

    let matches = filter_and_rank_signals(candidates, query, options);

    let submit_top = search_response.is_some_and(|resp| {
        resp.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))
    });
    if submit_top && let Some(first) = matches.first() {
        return PickerOutcome::Picked((*first).clone());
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

            for cand in matches {
                let label = cand.display_label();
                let hover = match &cand.canonical {
                    Some(canonical) => format!("{label}\ncanonical: {canonical}"),
                    None => label.clone(),
                };
                let button = egui::Button::new(label)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .min_size(egui::vec2(ui.available_width().max(60.0), 0.0));
                if ui.add(button).on_hover_text(hover).clicked() {
                    picked = Some(cand.clone());
                }
            }
        });

    match picked {
        Some(cand) => PickerOutcome::Picked(cand),
        None => PickerOutcome::None,
    }
}

/// Lower score means a stronger match. Returns None if any token fails to match.
fn score_candidate(candidate: &SignalCandidate, tokens: &[&str]) -> Option<u32> {
    let raw_lower = candidate.raw_name.to_lowercase();
    let unit_lower = candidate.unit.to_lowercase();
    let canonical_lower = candidate
        .canonical
        .as_deref()
        .map(str::to_lowercase)
        .unwrap_or_default();

    let mut total_score = 0_u32;
    for token in tokens {
        let best_token_score = [
            score_field(&raw_lower, token, 0),
            score_field(&canonical_lower, token, 20),
            score_field(&unit_lower, token, 40),
        ]
        .into_iter()
        .flatten()
        .min()?;

        total_score = total_score.saturating_add(best_token_score);
    }
    Some(total_score)
}

fn score_field(haystack: &str, needle: &str, field_penalty: u32) -> Option<u32> {
    if haystack.is_empty() || needle.is_empty() {
        return None;
    }
    if haystack == needle {
        return Some(field_penalty);
    }
    if haystack.starts_with(needle) {
        return Some(field_penalty + 2);
    }
    if let Some(pos) = haystack.find(needle) {
        return Some(field_penalty + 10 + (pos.min(50) as u32));
    }
    subsequence_gap_penalty(haystack, needle).map(|gap| field_penalty + 100 + gap)
}

fn subsequence_gap_penalty(haystack: &str, needle: &str) -> Option<u32> {
    let mut needle_chars = needle.chars();
    let mut current = needle_chars.next()?;
    let mut prev_match_idx: Option<usize> = None;
    let mut total_gap = 0_u32;

    for (idx, ch) in haystack.chars().enumerate() {
        if ch == current {
            if let Some(prev) = prev_match_idx {
                total_gap = total_gap.saturating_add((idx - prev - 1) as u32);
            }
            prev_match_idx = Some(idx);
            match needle_chars.next() {
                Some(next) => current = next,
                None => return Some(total_gap),
            }
        }
    }
    None
}
