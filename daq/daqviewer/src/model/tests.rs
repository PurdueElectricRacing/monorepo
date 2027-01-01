use crate::{action, effect, model, pane, test_support, ui};
use std::num;

#[test]
fn play_at_end_of_viewport_does_not_immediately_repause() {
    let mut app = test_support::TestViewer::empty();
    app.apply(action::Action::SetViewport {
        start_utc_ms: 1_000,
        end_utc_ms: 11_000,
    });
    app.apply(action::Action::SetPlayhead(11_000));

    app.step_at(0.0, Vec::new());
    app.apply(action::Action::SetPlaying(true));
    assert!(app.viewer.timeline.playing);

    app.step_at(0.05, Vec::new());
    assert!(
        app.viewer.timeline.playing,
        "clicking Play at end_utc_ms ({}) immediately re-paused on the next frame (playhead={})",
        app.viewer.timeline.end_utc_ms, app.viewer.timeline.playhead_utc_ms,
    );
}

#[test]
fn playback_clamps_frame_hitches_and_settles_at_end() {
    let mut app = test_support::TestViewer::empty();
    app.apply(action::Action::SetViewport {
        start_utc_ms: 1_000,
        end_utc_ms: 1_400,
    });
    app.apply(action::Action::SetPlayhead(1_000));
    app.apply(action::Action::SetPlaying(true));

    app.step_at(0.0, Vec::new());
    let before_hitch = app.viewer.timeline.playhead_utc_ms;
    app.step_at(10.0, Vec::new());
    let hitch_advance = app.viewer.timeline.playhead_utc_ms - before_hitch;
    assert!(
        app.viewer.timeline.playing && hitch_advance <= 250,
        "a 10s frame hitch must be clamped to <= 250ms (advanced={hitch_advance}ms, playing={})",
        app.viewer.timeline.playing,
    );

    app.step_at(10.20, Vec::new());
    app.step_at(10.40, Vec::new());
    assert_eq!(app.viewer.timeline.playhead_utc_ms, 1_400);
    assert!(!app.viewer.timeline.playing);
    assert!(
        !app.viewer.take_repaint_request(),
        "settled playback at end_utc_ms must stop requesting repaints"
    );
}

#[test]
fn add_pane_inserts_into_empty_and_existing_layouts_with_undo_redo() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let mut effects = Vec::new();
    assert!(viewer.layout.is_empty());

    viewer.apply(
        action::Action::AddPane(pane::Pane::line_plot()),
        &mut effects,
    );
    assert_eq!(viewer.layout.tiles.len(), 1);

    viewer.apply(
        action::Action::AddPane(pane::Pane::state_lane()),
        &mut effects,
    );
    let pane_count = viewer
        .layout
        .tiles
        .tiles()
        .filter(|tile| matches!(tile, egui_tiles::Tile::Pane(_)))
        .count();
    assert_eq!(pane_count, 2);

    viewer.apply(action::Action::Undo, &mut effects);
    let pane_count_after_first_undo = viewer
        .layout
        .tiles
        .tiles()
        .filter(|tile| matches!(tile, egui_tiles::Tile::Pane(_)))
        .count();
    assert_eq!(pane_count_after_first_undo, 1);

    viewer.apply(action::Action::Undo, &mut effects);
    assert!(viewer.layout.is_empty());

    viewer.apply(action::Action::Redo, &mut effects);
    viewer.apply(action::Action::Redo, &mut effects);
    let pane_count_after_redo = viewer
        .layout
        .tiles
        .tiles()
        .filter(|tile| matches!(tile, egui_tiles::Tile::Pane(_)))
        .count();
    assert_eq!(pane_count_after_redo, 2);
}

#[test]
fn request_active_superdbcs_deduplicates_tracks_failures_and_retries() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let hash_a = "a".repeat(64);
    let hash_b = "b".repeat(64);
    let make_part =
        |id: &str, hash: &str, start: i64, end: i64| daqcore::catalog::PartitionSummary {
            day_id: "day-1".to_owned(),
            descriptor: daqcore::query::PartitionDescriptor {
                partition_id: id.to_owned(),
                asset_id: "per27".to_owned(),
                superdbc_hash: hash.to_owned(),
                start_utc_ms: start,
                end_utc_ms: end,
            },
            clock_confidence: daqcore::ingest::clock::ClockConfidence::GpsSynced,
        };

    viewer.on_host_event(effect::HostEvent::CatalogLoaded {
        source: effect::CatalogSource::Remote,
        snapshot: daqcore::catalog::CatalogSnapshot {
            partitions: vec![
                make_part("p1", &hash_a, 1_000, 2_000),
                make_part("p2", &hash_a, 2_000, 3_000),
                make_part("p3", &hash_b, 3_000, 4_000),
            ],
            ..Default::default()
        },
    });
    let mut effects = Vec::new();
    viewer.apply(action::Action::SelectDay("day-1".to_owned()), &mut effects);

    viewer.request_active_superdbcs(&mut effects);
    assert_eq!(
        effects,
        vec![
            effect::Effect::FetchSuperDbc(hash_a.clone()),
            effect::Effect::FetchSuperDbc(hash_b.clone()),
        ]
    );

    effects.clear();
    viewer.request_active_superdbcs(&mut effects);
    assert!(effects.is_empty(), "in-flight superdbcs must not re-emit");

    viewer.on_host_event(effect::HostEvent::SuperDbcFailed {
        sha256: hash_a.clone(),
        error: "HTTP 503".to_owned(),
    });
    viewer.on_host_event(effect::HostEvent::CatalogFailed {
        source: effect::CatalogSource::Remote,
        error: "timeout".to_owned(),
    });
    viewer.on_host_event(effect::HostEvent::TileFailed {
        key: daqcore::query::tile::TileKey {
            partition_id: "p1".to_owned(),
            signal_key: "pack.voltage".to_owned(),
            lod: daqcore::series::LodTier::Overview1Hz,
        },
        error: "HTTP 429".to_owned(),
    });
    assert_eq!(viewer.load_error_count(), 3);

    viewer.apply(action::Action::OpenLoadErrors, &mut effects);
    let Some(ui::overlay::Modal::LoadErrors { entries }) = &viewer.overlay else {
        panic!("expected LoadErrors modal to open");
    };
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].label, "Catalog (Remote)");
    assert_eq!(entries[1].label, format!("SuperDBC {}", &hash_a[..12]));
    assert_eq!(entries[2].label, "Tile p1 · pack.voltage (1hz)");

    // Failed superdbcs should stay quiet until an explicit retry.
    effects.clear();
    viewer.request_active_superdbcs(&mut effects);
    assert!(effects.is_empty());

    viewer.apply(action::Action::RetryFailedFetches, &mut effects);
    assert_eq!(
        effects,
        vec![effect::Effect::RefreshCatalog(
            effect::CatalogSource::Remote
        )]
    );
    assert_eq!(viewer.load_error_count(), 0);

    effects.clear();
    viewer.request_active_superdbcs(&mut effects);
    assert_eq!(effects, vec![effect::Effect::FetchSuperDbc(hash_a.clone())]);

    let db = daqcore::superdbc::database::Database::builder()
        .signal("pack", "voltage", "V", None)
        .build()
        .expect("valid database");
    viewer.on_host_event(effect::HostEvent::SuperDbcLoaded {
        sha256: hash_a,
        database: Box::new(db),
    });
    effects.clear();
    viewer.request_active_superdbcs(&mut effects);
    assert!(effects.is_empty(), "loaded superdbcs must not re-emit");
}

#[test]
fn copy_share_and_download_actions_emit_expected_effects() {
    let mut viewer = model::ViewerModel::new(
        num::NonZeroUsize::new(16).expect("non-zero"),
        num::NonZeroUsize::new(16).expect("non-zero"),
    );
    let mut effects = Vec::new();
    let payload = action::CopyOrDownloadPayload {
        title: "Share Link".to_owned(),
        filename: "share_link.txt".to_owned(),
        mime: "text/plain".to_owned(),
        text: "http://192.168.1.10:3000/?day=day-1".to_owned(),
    };

    viewer.apply(action::Action::RequestShareLink, &mut effects);
    viewer.apply(
        action::Action::CopyOrDownload(payload.clone()),
        &mut effects,
    );
    viewer.apply(
        action::Action::DownloadFile {
            filename: "out.txt".to_owned(),
            mime: "text/plain".to_owned(),
            bytes: b"hello".to_vec(),
        },
        &mut effects,
    );

    assert_eq!(
        effects,
        vec![
            effect::Effect::CopyShareUrl,
            effect::Effect::CopyOrDownload(payload),
            effect::Effect::DownloadFile {
                filename: "out.txt".to_owned(),
                mime: "text/plain".to_owned(),
                bytes: b"hello".to_vec(),
            },
        ]
    );
}
