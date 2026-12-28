use crate::model;
use std::{
    collections::{BTreeMap, HashSet},
    hash,
};

const MAX_RESULTS: usize = 200;
const MIN_SEARCH_WIDTH: f32 = 80.0;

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
        if let Some(db) = viewer.query_engine.superdbcs.get(&part.superdbc_hash)
            && hashes.insert(part.superdbc_hash)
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

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl hash::Hash,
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

#[cfg(test)]
mod tests {
    use crate::{action, effect, model, ui};
    use std::num;

    fn candidate(
        raw_name: &str,
        unit: &str,
        canonical: Option<&str>,
    ) -> ui::signal_picker::SignalCandidate {
        ui::signal_picker::SignalCandidate {
            raw_name: raw_name.to_owned(),
            unit: unit.to_owned(),
            canonical: canonical.map(str::to_owned),
            is_discrete: false,
        }
    }

    #[test]
    fn enter_submits_top_match_and_ignores_empty_results() {
        let candidates = vec![
            candidate("Motor.Rpm", "rpm", Some("motor_speed")),
            candidate("Bms.PackVoltage", "V", Some("pack_voltage")),
            candidate("Bms.PackCurrent", "A", Some("pack_current")),
        ];

        let ctx = egui::Context::default();
        let mut picker = ui::signal_picker::SignalPicker::default();

        let run = |picker: &mut ui::signal_picker::SignalPicker,
                   input: egui::RawInput|
         -> (Option<ui::signal_picker::SignalCandidate>, egui::Pos2) {
            let mut picked = None;
            let mut input_center = egui::Pos2::ZERO;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let top = ui.cursor().min;
                    picked = picker.show(ui, "test_picker", &candidates);
                    input_center = egui::pos2(top.x + 40.0, top.y + 10.0);
                });
            });
            (picked, input_center)
        };

        // Frame 0: initial layout so we know where the single-line TextEdit sits.
        let (picked, search_pos) = run(&mut picker, egui::RawInput::default());
        assert_eq!(picked, None);

        // Frame 1: click the TextEdit to focus it.
        let focus_click = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(search_pos),
                egui::Event::PointerButton {
                    pos: search_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: search_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let (picked, _) = run(&mut picker, focus_click.clone());
        assert_eq!(picked, None);

        // Frame 2: type a multi-token query matching raw_name + unit.
        let type_query = egui::RawInput {
            events: vec![egui::Event::Text("pack v".to_owned())],
            ..Default::default()
        };
        let (picked, _) = run(&mut picker, type_query);
        assert_eq!(picked, None);

        // Frame 3: press Enter — TextEdit loses focus and submits the top match.
        let press_enter = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let (picked, _) = run(&mut picker, press_enter.clone());
        assert_eq!(
            picked.map(|c| c.raw_name),
            Some("Bms.PackVoltage".to_owned()),
            "pressing Enter in the search box should submit the top filtered match"
        );

        // Clear, refocus, type a non-matching query, and press Enter — must return None.
        picker.clear();
        let _ = run(&mut picker, focus_click);
        let _ = run(
            &mut picker,
            egui::RawInput {
                events: vec![egui::Event::Text("no_such_signal_xyz".to_owned())],
                ..Default::default()
            },
        );
        let (picked, _) = run(&mut picker, press_enter);
        assert_eq!(
            picked, None,
            "pressing Enter with zero matches should not pick anything"
        );
    }

    #[test]
    fn filter_signals_preserves_invariants_across_large_unicode_fuzz() {
        let mut candidates: Vec<ui::signal_picker::SignalCandidate> = (0..500)
            .map(|idx| {
                let unit = match idx % 4 {
                    0 => "V",
                    1 => "°C",
                    2 => "km/h",
                    _ => "μs",
                };
                let canonical = (idx % 3 == 0).then(|| format!("canon_sig_{idx:03}"));
                candidate(
                    &format!("Msg{:02}.Sig{:03}", idx % 25, idx),
                    unit,
                    canonical.as_deref(),
                )
            })
            .collect();
        candidates.push(candidate("Dash.Temp", "°C", Some("ambient_temp")));
        candidates.push(candidate("Gps.Speed", "km/h", Some("vehicle_speed")));

        let queries = [
            "",
            "   \t\n  ",
            "*",
            "msg01",
            "MSG01 °c",
            "vehicle_speed km/h",
            "μs canon_sig",
            "⚡🔥🦀",
            "a b c d e f g",
            "sig00",
            "°C",
        ];

        let mut picker = ui::signal_picker::SignalPicker::default();
        let mut run_filter = |query: &str| {
            picker.query = query.to_owned();
            picker.filter_signals(&candidates)
        };

        for query in queries {
            let first = run_filter(query);
            let second = run_filter(query);

            assert_eq!(
                first, second,
                "filtering must be deterministic for {query:?}"
            );
            if query.trim().is_empty() {
                assert!(
                    first.windows(2).all(|w| w[0].raw_name <= w[1].raw_name),
                    "empty query results must stay sorted by raw_name for {query:?}"
                );
            }

            // Adding a non-matching token must narrow results to empty.
            let narrowed = run_filter(&format!("{query} __never__"));
            assert!(narrowed.is_empty());
        }

        // Cross-field multi-token query (canonical + unit) must find the exact signal.
        let cross_field = run_filter("vehicle_speed km/h");
        assert_eq!(
            cross_field
                .iter()
                .map(|c| c.raw_name.as_str())
                .collect::<Vec<_>>(),
            vec!["Gps.Speed"]
        );

        // Deterministic pseudo-random token fuzz over 200 generated queries.
        let alphabet = [
            "msg", "sig", "0", "1", "2", "v", "°c", "μs", "canon", " ", "⚡",
        ];
        let mut seed: u64 = 0x5EED_CAFE_1234_5678;
        for _ in 0..200 {
            let mut query = String::new();
            for _ in 0..4 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let piece = alphabet[(seed >> 32) as usize % alphabet.len()];
                query.push_str(piece);
            }
            let base = run_filter(&query);
            let extended = run_filter(&format!("{query} 1"));
            assert!(extended.len() <= base.len());
        }
    }

    fn signal_json(
        name: &str,
        start_bit: u32,
        unit: &str,
        canonical: Option<&str>,
        choices: Option<&str>,
    ) -> String {
        let canonical = canonical
            .map(|c| format!("\"{c}\""))
            .unwrap_or_else(|| "null".to_owned());
        let choices = choices.unwrap_or("null");
        format!(
            r#"{{
                "signal_name": "{name}",
                "start_bit": {start_bit},
                "bit_length": 16,
                "byte_order": "little_endian",
                "raw_type": "unsigned",
                "data_type": "uint16_t",
                "scale": 1.0,
                "offset": 0.0,
                "unit": "{unit}",
                "canonical": {canonical},
                "choices": {choices},
                "display_format": null,
                "fault_priority": null,
                "limits": null,
                "description": ""
            }}"#
        )
    }

    fn message_json(name: &str, id: u32, signals: &[String]) -> String {
        format!(
            r#"{{
                "message_name": "{name}",
                "id": {id},
                "is_extended_id": false,
                "length_bytes": 8,
                "nominal_period_ms": null,
                "priority": 1,
                "transmitter": "MAIN",
                "receivers": [],
                "description": "",
                "signals": [{}]
            }}"#,
            signals.join(",")
        )
    }

    fn minimal_superdbc(
        content_hash: &str,
        messages: &[String],
    ) -> daqcore::superdbc::database::Database {
        let json = format!(
            r#"{{
                "content_hash": "{content_hash}",
                "versions": {{ "hash": "{content_hash}", "schema_version": "1.3" }},
                "buses": {{
                    "VCAN": {{
                        "bus_id": 0,
                        "baud_rate": 500000,
                        "nodes": [{{ "name": "MAIN", "is_external": false }}],
                        "messages": [{}]
                    }}
                }}
            }}"#,
            messages.join(",")
        );
        daqcore::superdbc::database::Database::from_json(&json).expect("valid test SuperDBC JSON")
    }

    #[test]
    fn collect_active_signals_deduplicates_active_day_and_falls_back_when_unloaded() {
        let hash_a = "a".repeat(64);
        let hash_b = "b".repeat(64);
        let hash_unloaded = "c".repeat(64);
        let db_a = minimal_superdbc(
            &hash_a,
            &[message_json(
                "Bms",
                256,
                &[
                    signal_json("PackVoltage", 0, "V", Some("pack_voltage"), None),
                    signal_json("FaultCode", 16, "", None, Some(r#"{"0":"OK","1":"FAULT"}"#)),
                ],
            )],
        );
        let db_b = minimal_superdbc(
            &hash_b,
            &[
                message_json(
                    "Bms",
                    256,
                    &[signal_json("PackVoltage", 0, "V", None, None)],
                ),
                message_json(
                    "Inverter",
                    257,
                    &[signal_json("Torque", 0, "Nm", None, None)],
                ),
            ],
        );

        let mut viewer = model::ViewerModel::new(
            num::NonZeroUsize::new(16).expect("non-zero"),
            num::NonZeroUsize::new(8).expect("non-zero"),
        );
        viewer.on_host_event(effect::HostEvent::SuperDbcLoaded {
            sha256: hash_a.clone(),
            database: Box::new(db_a),
        });
        viewer.on_host_event(effect::HostEvent::SuperDbcLoaded {
            sha256: hash_b.clone(),
            database: Box::new(db_b),
        });

        let make_part =
            |day_id: &str, partition_id: &str, hash: &str| daqcore::catalog::PartitionSummary {
                day_id: day_id.to_owned(),
                descriptor: daqcore::query::PartitionDescriptor {
                    partition_id: partition_id.to_owned(),
                    asset_id: "per27".to_owned(),
                    superdbc_hash: hash.to_owned(),
                    start_utc_ms: 1_000,
                    end_utc_ms: 2_000,
                },
                clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
            };

        viewer.on_host_event(effect::HostEvent::CatalogLoaded {
            source: effect::CatalogSource::Local,
            snapshot: daqcore::catalog::CatalogSnapshot {
                partitions: vec![
                    make_part("day-1", "p1", &hash_a),
                    make_part("day-1", "p2", &hash_b),
                    make_part("day-2", "p3", &hash_unloaded),
                ],
                ..Default::default()
            },
        });

        let mut effects = Vec::new();
        viewer.apply(action::Action::SelectDay("day-1".to_owned()), &mut effects);
        let active = ui::signal_picker::collect_active_signals(&viewer);
        assert_eq!(
            active
                .iter()
                .map(|c| (c.raw_name.as_str(), c.unit.as_str(), c.is_discrete))
                .collect::<Vec<_>>(),
            vec![
                ("Bms.FaultCode", "", true),
                ("Bms.PackVoltage", "V", false),
                ("Inverter.Torque", "Nm", false),
            ]
        );
        assert_eq!(active[1].canonical.as_deref(), Some("pack_voltage"));

        // Selecting a day whose SuperDBC isn't loaded should fall back to all loaded DBs.
        viewer.apply(action::Action::SelectDay("day-2".to_owned()), &mut effects);
        let fallback = ui::signal_picker::collect_active_signals(&viewer);
        assert_eq!(fallback.len(), 3);
    }
}
