use crate::{action, effect, pane, test_support, ui};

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
fn add_pane_splits_tabs_assigns_custom_ids_and_undoes() {
    let mut app = test_support::TestViewer::empty();
    app.apply(action::Action::AddPane(pane::Pane::LinePlot {
        traces: Vec::new(),
    }));
    // Stepping once lets egui_tiles wrap the single pane in Container::Tabs.
    app.step(Vec::new());

    app.apply(action::Action::AddPane(pane::Pane::StateLane {
        channels: Vec::new(),
    }));
    let root_id = app.viewer.layout.root.expect("layout root");
    assert!(
        matches!(
            app.viewer.layout.tiles.get(root_id),
            Some(egui_tiles::Tile::Container(egui_tiles::Container::Linear(linear)))
                if linear.dir == egui_tiles::LinearDir::Vertical && linear.children.len() == 2
        ),
        "adding a second pane after Tabs simplification must split vertically"
    );

    for _ in 0..2 {
        app.apply(action::Action::AddPane(pane::Pane::Custom {
            kind: "HIL".to_owned(),
            id: String::new(),
        }));
    }
    let mut custom_ids: Vec<&str> = app
        .viewer
        .layout
        .tiles
        .iter()
        .filter_map(|(_, tile)| match tile {
            egui_tiles::Tile::Pane(pane::Pane::Custom { id, .. }) => Some(id.as_str()),
            _ => None,
        })
        .collect();
    custom_ids.sort();
    assert_eq!(custom_ids, vec!["HIL-1", "HIL-2"]);

    let before_undo = app.viewer.layout.clone();
    app.apply(action::Action::Undo);
    assert_eq!(
        app.viewer.layout.tiles.iter().count(),
        before_undo.tiles.iter().count() - 1
    );
    app.apply(action::Action::Redo);
    assert_eq!(app.viewer.layout, before_undo);
}

#[test]
fn fetch_dedup_retry_and_load_errors_auto_close() {
    let mut app = test_support::TestViewer::with_day(0, 100_000, 0, 100_000);
    let hash = "a".repeat(64);

    let first = app.step(Vec::new());
    assert_eq!(first, vec![effect::Effect::FetchSuperDbc(hash.clone())]);
    assert!(
        app.step(Vec::new()).is_empty(),
        "in-flight SuperDBC must not be re-fetched on subsequent frames"
    );

    app.viewer.on_host_event(effect::HostEvent::SuperDbcFailed {
        sha256: hash.clone(),
        error: "timeout".to_owned(),
    });
    app.viewer.on_host_event(effect::HostEvent::CatalogFailed {
        source: effect::CatalogSource::Remote,
        error: "offline".to_owned(),
    });
    app.viewer.on_host_event(effect::HostEvent::TileFailed {
        key: daqcore::query::tile::TileKey {
            partition_id: "p1".to_owned(),
            signal_key: "Motor.Rpm".to_owned(),
            lod: daqcore::series::LodTier::FullRes,
        },
        error: "503".to_owned(),
    });
    assert!(
        app.step(Vec::new()).is_empty(),
        "failed SuperDBC must not be re-fetched until retried"
    );

    app.apply(action::Action::OpenOverlay(ui::overlay::Modal::LoadErrors));
    app.step(Vec::new());
    assert_eq!(app.viewer.overlay, Some(ui::overlay::Modal::LoadErrors));

    let retry_effects = app.apply(action::Action::RetryFailedFetches);
    assert_eq!(
        retry_effects,
        vec![effect::Effect::RefreshCatalog(
            effect::CatalogSource::Remote
        )]
    );
    assert!(app.viewer.tile_states.is_empty());

    let post_retry = app.step(Vec::new());
    assert_eq!(post_retry, vec![effect::Effect::FetchSuperDbc(hash)]);
    assert_eq!(
        app.viewer.overlay, None,
        "LoadErrors modal must auto-close once all failed loads are cleared"
    );
}
