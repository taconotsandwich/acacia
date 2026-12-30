use super::*;
use crate::test_support::editor_events::Recorder;
use acacia_editor::test_play_backend::{Backend, session};

#[path = "editor_events/payloads.rs"]
mod payloads;

fn editor() -> Rc<RefCell<EditorSession>> {
    crate::initialize_editor_registry();
    Rc::new(RefCell::new(session(Backend::default())))
}

#[test]
fn hierarchy_notifications_track_structure_and_names_without_transform_edits() {
    let session = editor();
    session.borrow_mut().create_node();
    let node = session.borrow().selected_node_ids()[0].clone();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    session.borrow_mut().rename_node(&node, "Renamed");
    events.deliver(&session);
    let heard = code.take();
    assert!(
        heard
            .iter()
            .any(|event| serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"] == "hierarchyChanged")
    );
    session
        .borrow_mut()
        .set_node_transform(&node, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    events.deliver(&session);
    assert!(
        !code
            .take()
            .iter()
            .any(|event| { serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"] == "hierarchyChanged" })
    );
    events.deliver(&session);
    assert!(code.take().is_empty());
}

#[test]
fn selection_change_raises_selection_changed_once() {
    let session = editor();
    session.borrow_mut().create_node();
    let node = session.borrow().selected_node_ids()[0].clone();
    session.borrow_mut().clear_selection();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    session.borrow_mut().select_node(&node);
    events.deliver(&session);
    events.deliver(&session);

    let heard = code.take();
    assert_eq!(heard.len(), 3, "{heard:?}");
    assert_eq!(
        heard[..2],
        [
            EditorEvent::SelectionChanged {
                previous: Vec::new(),
                current: vec![node],
            }
            .to_json(),
            EditorEvent::UndoChanged {
                can_undo: true,
                can_redo: false,
                next_undo_label: Some("Select node Node".to_string()),
                next_redo_label: None,
            }
            .to_json(),
        ]
    );
    let console_event: serde_json::Value = serde_json::from_str(&heard[2]).unwrap();
    assert_eq!(console_event["kind"], "consoleEntryReceived");
    assert_eq!(console_event["entry"]["category"], "command");
}

#[test]
fn changes_are_told_in_order_and_only_to_connected_code() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    session.borrow_mut().create_node();
    events.deliver(&session);
    events.connect(code.clone(), &session.borrow());
    assert!(code.take().is_empty(), "connecting tells nothing");

    session
        .borrow_mut()
        .new_world(Some("assets/worlds/second.acacia".into()));
    session.borrow_mut().create_node();
    events.deliver(&session);
    let heard = code.take();
    let kinds: Vec<_> = heard
        .iter()
        .map(|event| {
            serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "worldChanged",
            "hierarchyChanged",
            "selectionChanged",
            "undoChanged",
            "consoleEntryReceived",
        ]
    );
    assert!(heard[0].contains("assets/worlds/second.acacia"), "{heard:?}");

    events.disconnect();
    session.borrow_mut().create_node();
    events.deliver(&session);
    events.run_hooks(PlayModeHook::ExitingEditMode, &session);
    assert!(code.take().is_empty(), "disconnected code hears nothing");
}

#[test]
fn packages_raise_their_payload_free_events_by_wire_kind() {
    let session = editor();
    let events = EditorEvents::default();
    assert!(
        events.raise_package_event("tilemapBrushChanged"),
        "a known kind is raised even before code connects"
    );
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    assert!(code.take().is_empty(), "unconnected raises are not kept");

    assert!(events.raise_package_event("terrain2dPointSelectionChanged"));
    assert!(events.raise_package_event("tilemapBrushChanged"));
    assert!(!events.raise_package_event("hierarchyChanged"));
    assert!(!events.raise_package_event("tilemapBrush"));
    events.deliver(&session);
    assert_eq!(
        code.take(),
        [
            EditorEvent::Terrain2DPointSelectionChanged.to_json(),
            EditorEvent::TilemapBrushChanged.to_json(),
        ]
    );
}

#[test]
fn failures_reach_the_console() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Rc::new(Recorder::with_failures(&session, true));
    events.connect(code, &session.borrow());

    events.run_hooks(PlayModeHook::ExitingPlayMode, &session);
    session.borrow_mut().create_node();
    events.deliver(&session);

    let messages: Vec<_> = session
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| entry.message.clone())
        .collect();
    assert_eq!(
        messages,
        [
            "Editor exitingPlayMode hooks failed: the hook threw",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor menu validators could not be read: a validator threw",
        ]
    );
    // Delivery errors recorded by `deliver` itself must not re-trigger on the next delivery.
    events.deliver(&session);
    let after: Vec<_> = session
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| entry.message.clone())
        .collect();
    assert_eq!(after.len(), messages.len());
}

#[test]
fn menu_state_is_read_on_connect_after_any_change_and_after_a_command() {
    const BAKE: &str = "menu:Tools/Bake";
    let session = editor();
    session.borrow_mut().create_node();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    code.disable(&[BAKE]);
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    assert!(!events.command_enabled(BAKE));
    assert_eq!(code.menu_reads.get(), 1);

    code.disable(&[]);
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 1, "nothing changed");
    session.borrow_mut().clear_selection();
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 2);
    assert!(events.command_enabled(BAKE));

    events.invalidate_menu_state();
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 3, "one of its commands ran");

    // A command that opens another world and leaves the selection empty.
    code.disable(&[BAKE]);
    session
        .borrow_mut()
        .new_world(Some("assets/worlds/second.acacia".into()));
    events.deliver(&session);
    assert_eq!(code.menu_reads.get(), 4, "the world changed");
    assert!(!events.command_enabled(BAKE));

    events.disconnect();
    assert!(events.command_enabled(BAKE), "no code, no validators");
}

fn web_build() -> PlayerBuild {
    PlayerBuild::new(acacia_engine_packages::platform_build_target("web").unwrap(), "release")
}

fn failed_web_build() -> PlayerBuildReport {
    PlayerBuildReport::without_worker(
        web_build(),
        acacia_editor_protocol::build::BuildResultKind::Failed,
        std::time::Duration::from_millis(1500),
        vec!["link failed".into()],
    )
}

fn build_console(session: &RefCell<EditorSession>) -> Vec<String> {
    session
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "build")
        .map(|entry| entry.message.clone())
        .collect()
}

#[test]
fn preprocess_fails_with_the_first_processor_that_threw() {
    let session = editor();
    let events = EditorEvents::default();
    assert!(
        events.preprocess_build(&web_build()).is_ok(),
        "with no code there is nothing to run"
    );

    let code = Recorder::new(&session);
    code.fail_builds(&["first", "second"]);
    events.connect(code.clone(), &session.borrow());
    assert!(matches!(
        events.preprocess_build(&web_build()),
        Err(crate::editor_events::BuildPreprocessError::Processor(ref message)) if message == "first"
    ));
    let heard: serde_json::Value = serde_json::from_str(&code.take()[0]).unwrap();
    assert_eq!(
        heard,
        serde_json::json!({
            "stage": "preprocess",
            "build": web_build().to_json(),
            "jobs": 0,
        })
    );

    events.connect(Rc::new(Recorder::with_failures(&session, true)), &session.borrow());
    let err = events.preprocess_build(&web_build()).unwrap_err();
    assert!(matches!(err, crate::editor_events::BuildPreprocessError::RunFailed(_)));
    assert_eq!(
        err.to_string(),
        "Build preprocessors could not run: the session is gone"
    );
}

#[test]
fn build_events_follow_the_observed_changes() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.build_started(web_build());
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    assert!(code.take().is_empty(), "unconnected code hears no build");

    events.build_started(web_build());
    session.borrow_mut().create_node();
    events.postprocess_build(failed_web_build(), &session);
    events.deliver(&session);

    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    let names: Vec<_> = heard
        .iter()
        .map(|json| json.get("kind").unwrap_or(&json["stage"]).as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "postprocess",
            "hierarchyChanged",
            "selectionChanged",
            "undoChanged",
            "consoleEntryReceived",
            "buildStarted",
            "buildFinished"
        ]
    );
    let build = web_build().to_json();
    assert_eq!(heard[5], serde_json::json!({ "kind": "buildStarted", "build": build }));
    assert_eq!(
        heard[6],
        serde_json::json!({
            "kind": "buildFinished",
            "report": failed_web_build().report,
        })
    );
    assert_eq!(heard[0]["jobs"], 0, "no session borrow is held");
}

#[test]
fn postprocessor_failures_reach_the_console_and_the_build_still_finishes() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    code.fail_builds(&["Build postprocessor Studio.Upload failed: offline"]);
    events.connect(code.clone(), &session.borrow());

    events.postprocess_build(failed_web_build(), &session);
    events.deliver(&session);

    assert_eq!(
        build_console(&session),
        ["Build postprocessor Studio.Upload failed: offline"]
    );
    let finished: serde_json::Value = serde_json::from_str(code.take().last().unwrap()).unwrap();
    assert_eq!(finished["kind"], "buildFinished");

    events.connect(Rc::new(Recorder::with_failures(&session, true)), &session.borrow());
    events.postprocess_build(failed_web_build(), &session);
    assert_eq!(
        build_console(&session).last().unwrap(),
        "Build postprocessors could not run: the session is gone"
    );
}

fn asset_console(session: &RefCell<EditorSession>) -> Vec<String> {
    session
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "assets")
        .map(|entry| entry.message.clone())
        .collect()
}

#[test]
fn asset_postprocessor_failures_reach_the_console_and_the_change_is_still_told() {
    let session = editor();
    let events = EditorEvents::default();
    let changes = ImportedAssetChanges {
        events: vec![crate::import_watcher::AssetChangeEvent::imported(
            acacia_core::AssetId::new(),
            "assets/test.asset",
        )],
    };
    events.postprocess_assets(changes.clone(), &session);
    let code = Recorder::new(&session);
    code.fail_assets(&["Asset postprocessor Studio.Atlas failed: no room"]);
    events.connect(code.clone(), &session.borrow());
    events.postprocess_assets(ImportedAssetChanges::default(), &session);
    assert!(code.take().is_empty(), "an empty import runs nothing");

    events.postprocess_assets(changes.clone(), &session);
    events.deliver(&session);

    assert_eq!(
        asset_console(&session),
        ["Asset postprocessor Studio.Atlas failed: no room"]
    );
    assert_eq!(
        code.take().last().unwrap(),
        &EditorEvent::AssetsChanged(changes.clone()).to_json()
    );

    events.connect(Rc::new(Recorder::with_failures(&session, true)), &session.borrow());
    events.postprocess_assets(changes, &session);
    assert_eq!(
        asset_console(&session).last().unwrap(),
        "Asset postprocessors could not run: the session is gone"
    );
}

#[test]
fn console_entries_raise_console_entry_received_with_recorded_metadata() {
    use std::time::{Duration, UNIX_EPOCH};

    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    let stamped = UNIX_EPOCH + Duration::new(1_792_454_400, 123_456_700); // 2026-10-20T00:00:00.1234567Z
    let mut play_error = ConsoleEntry::error("boom", "gameplay")
        .with_timestamp(stamped)
        .with_frame(42)
        .with_stack_trace(Some("at Update() in Game.cs:19".into()));
    play_error.instance = Some("client".into());

    {
        let mut session = session.borrow_mut();
        session.set_console_frame(7);
        session.push_console_entry(ConsoleEntry::info("ready", "editor"));
        session.push_console_entry(ConsoleEntry::warn("watch out", "diagnostics"));
        session.push_console_entry(play_error);
    }
    events.deliver(&session);
    events.deliver(&session);

    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(heard.len(), 3, "{heard:?}");

    assert_eq!(heard[0]["kind"], "consoleEntryReceived");
    assert_eq!(heard[0]["entry"]["id"], 1);
    assert_eq!(heard[0]["entry"]["frame"], 7);
    assert_eq!(heard[0]["entry"]["level"], "Log");
    assert_eq!(heard[0]["entry"]["category"], "editor");
    assert_eq!(heard[0]["entry"]["source"], "editor");
    assert_eq!(heard[0]["entry"]["message"], "ready");
    assert_eq!(heard[0]["entry"]["stackTrace"], serde_json::Value::Null);

    assert_eq!(heard[1]["entry"]["id"], 2);
    assert_eq!(heard[1]["entry"]["frame"], 7);
    assert_eq!(heard[1]["entry"]["level"], "Warning");
    assert_eq!(heard[1]["entry"]["category"], "diagnostics");
    assert_eq!(heard[1]["entry"]["source"], "editor");

    assert_eq!(heard[2]["entry"]["id"], 3);
    assert_eq!(heard[2]["entry"]["timestamp"], "2026-10-20T00:00:00.1234567Z");
    assert_eq!(heard[2]["entry"]["frame"], 42);
    assert_eq!(heard[2]["entry"]["level"], "Error");
    assert_eq!(heard[2]["entry"]["category"], "gameplay");
    assert_eq!(heard[2]["entry"]["source"], "client");
    assert_eq!(heard[2]["entry"]["message"], "boom");
    assert_eq!(heard[2]["entry"]["stackTrace"], "at Update() in Game.cs:19");
}

#[test]
fn console_entry_events_survive_clear_and_trim_without_renumbering() {
    let session = editor();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());

    session
        .borrow_mut()
        .push_console_entry(ConsoleEntry::info("before clear", "test"));
    events.deliver(&session);
    let first: serde_json::Value = serde_json::from_str(&code.take()[0]).unwrap();
    assert_eq!(first["entry"]["id"], 1);

    session.borrow_mut().clear_console();
    events.deliver(&session);
    assert!(code.take().is_empty(), "clearing the console emits no entry");

    session
        .borrow_mut()
        .push_console_entry(ConsoleEntry::warn("after clear", "test"));
    events.deliver(&session);
    let after_clear: serde_json::Value = serde_json::from_str(&code.take()[0]).unwrap();
    assert_eq!(after_clear["entry"]["id"], 2);
    assert_eq!(after_clear["entry"]["message"], "after clear");

    for index in 0..2_005 {
        session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::info(format!("burst {index}"), "test"));
    }
    events.deliver(&session);
    let burst: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(burst.last().unwrap()["entry"]["id"], 2_007);
    assert_eq!(burst.last().unwrap()["entry"]["message"], "burst 2004");
}

#[test]
fn log_entry_to_console_preserves_frame_and_stack_trace() {
    let entry = acacia_console::LogEntry {
        id: 1,
        timestamp_ms: 0.0,
        frame_number: Some(31),
        level: acacia_console::LogLevel::Error,
        category: "acacia::render".into(),
        message: "device lost".into(),
        source: acacia_console::LogSource::Engine,
        stack_trace: Some("stack frame 0".into()),
        context_entity: None,
    };
    let converted = crate::logs::log_entry_to_console(&entry);
    assert_eq!(converted.frame, Some(31));
    assert_eq!(converted.stack_trace.as_deref(), Some("stack frame 0"));
    assert_eq!(converted.source, "acacia::render");
    assert_eq!(converted.message, "device lost");

    let zero = acacia_console::LogEntry {
        frame_number: Some(0),
        ..entry.clone()
    };
    assert_eq!(crate::logs::log_entry_to_console(&zero).frame, Some(0));

    let unstamped = acacia_console::LogEntry {
        frame_number: None,
        ..entry
    };
    assert_eq!(crate::logs::log_entry_to_console(&unstamped).frame, None);
}

#[test]
fn utc_rfc3339_formats_epoch_leap_day_and_subsecond_ticks() {
    use std::time::{Duration, UNIX_EPOCH};

    assert_eq!(wire::format_utc_rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    assert_eq!(
        wire::format_utc_rfc3339(UNIX_EPOCH + Duration::new(1_709_210_096, 500_000_000)),
        "2024-02-29T12:34:56.5000000Z"
    );
    assert_eq!(
        wire::format_utc_rfc3339(UNIX_EPOCH + Duration::new(1_792_454_400, 0)),
        "2026-10-20T00:00:00Z"
    );
}

fn sample_profiler_frame(frame_number: u64) -> acacia_profiler::ProfilerFrame {
    use std::time::Duration;
    acacia_profiler::ProfilerFrame {
        frame_number,
        total_us: 2_500.0,
        dropped_spans: 1,
        phases: acacia_profiler::PhaseTimings {
            early_update: Duration::from_micros(100),
            fixed_update: Duration::from_micros(200),
            update: Duration::from_micros(1_200),
            late_update: Duration::from_micros(150),
            pre_render: Duration::from_micros(50),
            render: Duration::from_micros(700),
            post_render: Duration::from_micros(100),
            fixed_update_iterations: 2,
        },
        systems: vec![acacia_profiler::SystemTiming {
            name: "movement".into(),
            phase: "Update".into(),
            start_us: 300.0,
            duration_us: 450.0,
            thread_index: 1,
            exclusive: false,
        }],
        spans: vec![acacia_profiler::SpanRecord {
            name: "physics_step".into(),
            start_us: 100.0,
            duration_us: 200.0,
            depth: 2,
            thread_id: 9,
        }],
        counters: vec![acacia_profiler::CounterRecord {
            name: "draw_calls".into(),
            value: 42,
        }],
        gauges: vec![acacia_profiler::GaugeRecord {
            name: "fps".into(),
            value: 120.5,
        }],
        gpu_passes: vec![acacia_profiler::GpuPassTiming {
            name: "shadow_pass".into(),
            duration_us: 310.25,
        }],
    }
}

fn viewport_render_with_profiler() -> crate::render_coordinator::RenderCoordinator {
    use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
    use crate::test_support::world_view::TestWorldView;
    use crate::world_view::WorldView;

    let mut viewport = TestWorldView::new(1, 1);
    let world_file = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "World".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: uuid::Uuid::new_v4(),
            name: "World".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(acacia_node::TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    viewport.reload_world(&world_file).unwrap();
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_app::ProfilerPlugin);
    if let Some(world) = viewport.world_mut() {
        let config = app.world.remove_resource::<acacia_app::ProfilerConfigRes>().unwrap();
        let state = app.world.remove_resource::<acacia_app::ProfilerStateRes>().unwrap();
        world.insert_resource(config);
        world.insert_resource(state);
    }
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn push_viewport_frame(render: &crate::render_coordinator::RenderCoordinator, frame: acacia_profiler::ProfilerFrame) {
    render.with_viewport(|viewport| {
        viewport
            .world_mut()
            .unwrap()
            .resource_mut::<acacia_app::ProfilerStateRes>()
            .0
            .push(frame);
    });
}

#[test]
fn profiler_frames_raise_profiler_frame_received_even_with_profiler_panel_closed() {
    let session = editor();
    let render = viewport_render_with_profiler();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    events.seed_profiler_viewport(render.latest_profiler_frame_number());

    push_viewport_frame(&render, sample_profiler_frame(0));
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    events.observe_viewport_profiler(&render);
    events.deliver(&session);

    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0]["kind"], "profilerFrameReceived");
    assert_eq!(heard[0]["frame"]["frameNumber"], 0);
    assert_eq!(heard[0]["frame"]["totalUs"], 2_500.0);
    assert_eq!(heard[0]["frame"]["droppedSpans"], 1);
    assert_eq!(heard[0]["frame"]["phases"]["updateUs"], 1_200.0);
    assert_eq!(heard[0]["frame"]["phases"]["fixedUpdateIterations"], 2);
    assert_eq!(heard[0]["frame"]["systems"][0]["name"], "movement");
    assert_eq!(heard[0]["frame"]["systems"][0]["threadIndex"], 1);
    assert_eq!(heard[0]["frame"]["spans"][0]["name"], "physics_step");
    assert_eq!(heard[0]["frame"]["spans"][0]["depth"], 2);
    assert_eq!(heard[0]["frame"]["counters"][0]["value"], 42);
    assert_eq!(heard[0]["frame"]["gauges"][0]["value"], 120.5);
    assert_eq!(heard[0]["frame"]["gpuPasses"][0]["name"], "shadow_pass");

    // Multi-frame burst arrives oldest first.
    push_viewport_frame(&render, sample_profiler_frame(1));
    push_viewport_frame(&render, sample_profiler_frame(2));
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    let burst_ids: Vec<u64> = code
        .take()
        .iter()
        .map(|json| {
            serde_json::from_str::<serde_json::Value>(json).unwrap()["frame"]["frameNumber"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(burst_ids, [1, 2]);

    // Reconnecting seeds the viewport cursor so pre-existing buffered frames do not replay.
    events.connect(code.clone(), &session.borrow());
    events.seed_profiler_viewport(render.latest_profiler_frame_number());
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    assert!(code.take().is_empty());

    // Clearing the ring buffer and restarting at frame 0 emits frame 0 again.
    render.clear_profiler();
    events.observe_viewport_profiler(&render);
    push_viewport_frame(&render, sample_profiler_frame(0));
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    let after_clear: Vec<u64> = code
        .take()
        .iter()
        .map(|json| {
            serde_json::from_str::<serde_json::Value>(json).unwrap()["frame"]["frameNumber"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(after_clear, [0]);

    // Clearing and pushing a restarted frame before the next observation also emits it.
    push_viewport_frame(&render, sample_profiler_frame(5));
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    let _ = code.take();
    render.clear_profiler();
    push_viewport_frame(&render, sample_profiler_frame(0));
    events.observe_viewport_profiler(&render);
    events.deliver(&session);
    let restarted: Vec<u64> = code
        .take()
        .iter()
        .map(|json| {
            serde_json::from_str::<serde_json::Value>(json).unwrap()["frame"]["frameNumber"]
                .as_u64()
                .unwrap()
        })
        .collect();
    assert_eq!(restarted, [0]);

    // Non-finite floats serialize cleanly as 0.0 instead of failing JSON encoding.
    let mut non_finite = sample_profiler_frame(6);
    non_finite.gauges[0].value = f64::NAN;
    let encoded: serde_json::Value =
        serde_json::from_str(&EditorEvent::ProfilerFrameReceived(Box::new(non_finite)).to_json()).unwrap();
    assert_eq!(encoded["frame"]["gauges"][0]["value"], 0.0);
    render.shutdown();
}

#[test]
fn console_and_profiler_events_gate_observation_and_skip_validators_and_refreshes() {
    let session = editor();
    let render = viewport_render_with_profiler();
    let events = EditorEvents::default();
    let code = Recorder::new(&session);
    code.unsubscribe_all();
    events.connect(code.clone(), &session.borrow());
    events.seed_profiler_viewport(render.latest_profiler_frame_number());
    // Initial connect runs validators once.
    assert!(events.deliver(&session));
    assert_eq!(code.menu_reads.get(), 1);
    assert_eq!(code.raised_events.get(), 0);

    // Without subscribers: console entries and profiler frames over several ticks
    // raise nothing, run no validators, and request no window refresh.
    for frame in 1..=4 {
        session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::info(format!("ignored {frame}"), "test"));
        push_viewport_frame(&render, sample_profiler_frame(frame));
        events.observe_viewport_profiler(&render);
        assert!(!events.deliver(&session));
    }
    assert_eq!(code.raised_events.get(), 0);
    assert_eq!(code.menu_reads.get(), 1);
    assert!(code.take().is_empty());

    // Subscribe to both diagnostic streams and seed viewport cursor: backlog is skipped.
    code.subscribe(EditorEventKind::ConsoleEntryReceived);
    code.subscribe(EditorEventKind::ProfilerFrameReceived);
    events.seed_profiler_viewport(render.latest_profiler_frame_number());
    events.observe_viewport_profiler(&render);
    assert!(!events.deliver(&session));
    assert_eq!(code.raised_events.get(), 0);

    // New console entries and profiler frames reach subscribers without running
    // menu validators or returning true (refresh) from deliver().
    for frame in 5..=7 {
        session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::info(format!("live {frame}"), "test"));
        push_viewport_frame(&render, sample_profiler_frame(frame));
        events.observe_viewport_profiler(&render);
        assert!(!events.deliver(&session));
    }
    assert_eq!(code.raised_events.get(), 6);
    assert_eq!(code.menu_reads.get(), 1, "diagnostic streams must not run validators");
    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    let messages: Vec<&str> = heard
        .iter()
        .filter(|event| event["kind"] == "consoleEntryReceived")
        .map(|event| event["entry"]["message"].as_str().unwrap())
        .collect();
    let frames: Vec<u64> = heard
        .iter()
        .filter(|event| event["kind"] == "profilerFrameReceived")
        .map(|event| event["frame"]["frameNumber"].as_u64().unwrap())
        .collect();
    assert_eq!(messages, ["live 5", "live 6", "live 7"]);
    assert_eq!(frames, [5, 6, 7]);

    // Unsubscribing stops both streams again.
    code.unsubscribe(EditorEventKind::ConsoleEntryReceived);
    code.unsubscribe(EditorEventKind::ProfilerFrameReceived);
    for frame in 8..=10 {
        session
            .borrow_mut()
            .push_console_entry(ConsoleEntry::info(format!("after unsub {frame}"), "test"));
        push_viewport_frame(&render, sample_profiler_frame(frame));
        events.observe_viewport_profiler(&render);
        assert!(!events.deliver(&session));
    }
    assert_eq!(code.raised_events.get(), 6);
    assert_eq!(code.menu_reads.get(), 1);
    render.shutdown();
}

#[test]
fn console_handler_logging_via_tracing_does_not_loop_while_other_threads_still_raise() {
    use tracing_subscriber::layer::SubscriberExt;

    struct TracingConsoleHandler {
        heard: RefCell<Vec<String>>,
        sender: acacia_console::LogCollectorSender,
    }

    impl EditorCode for TracingConsoleHandler {
        fn run_hooks(&self, _hook: PlayModeHook) -> Result<(), EditorCodeError> {
            Ok(())
        }

        fn has_subscribers(&self, kind: EditorEventKind) -> bool {
            kind == EditorEventKind::ConsoleEntryReceived
        }

        fn raise(&self, event: &EditorEvent) -> Result<(), EditorCodeError> {
            let EditorEvent::ConsoleEntryReceived { entry, .. } = event else {
                return Ok(());
            };
            let call_index = self.heard.borrow().len();
            self.heard.borrow_mut().push(entry.message.clone());
            if call_index == 0 {
                // Exceed the 256-entry per-tick BackgroundWork drain cap on the handler's own thread.
                for index in 0..260 {
                    tracing::warn!(target: "acacia::test_reentrant", "handler trace {index}");
                }
                // Concurrently log from another thread while the handler is running.
                let sender = self.sender.clone();
                std::thread::spawn(move || {
                    let subscriber =
                        tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
                    let _guard = acacia_tracing_test_support::set_subscriber(subscriber);
                    tracing::warn!(target: "acacia::test_other_thread", "other thread while handling");
                })
                .join()
                .unwrap();
            } else if call_index < 6 {
                tracing::warn!(target: "acacia::test_reentrant", "handler repeat {call_index}");
            }
            Ok(())
        }

        fn disabled_commands(&self) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }

        fn run_build_processors(&self, _stage: &BuildStage) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }

        fn run_asset_postprocessors(&self, _changes: &ImportedAssetChanges) -> Result<Vec<String>, EditorCodeError> {
            Ok(Vec::new())
        }
    }

    crate::initialize_editor_registry();
    let (sender, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        crate::editor_services::EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: editor(),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap(),
    );
    let handler = Rc::new(TracingConsoleHandler {
        heard: RefCell::new(Vec::new()),
        sender: sender.clone(),
    });
    services
        .editor_events
        .connect(handler.clone(), &services.session().borrow());
    let thumbnails = crate::thumbnails::ThumbnailCache::new(|image| image);

    {
        let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
        let _tracing = acacia_tracing_test_support::set_subscriber(subscriber);
        let _host = services.extension_scope();
        services
            .session()
            .borrow_mut()
            .push_console_entry(ConsoleEntry::info("external 1", "test"));
        for _ in 0..5 {
            let mut session = services.session().borrow_mut();
            let _ = services
                .background()
                .tick(&mut session, services.render(), &thumbnails, std::time::Instant::now());
            drop(session);
            services.deliver_editor_events();
        }
    }

    assert_eq!(
        *handler.heard.borrow(),
        ["external 1", "other thread while handling"],
        "handler tracing logs must not retrigger ConsoleEntryReceived across drains, \
         while other-thread logs still raise"
    );
    let snapshot = services.session().borrow().snapshot();
    let handler_count = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.source == "acacia::test_reentrant")
        .count();
    assert!(
        handler_count >= 260,
        "handler tracing entries must still appear in Console, got {handler_count}"
    );
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "other thread while handling"),
        "other-thread tracing entry must appear in Console"
    );
    services.shutdown();
}

#[test]
fn tracing_log_entry_uses_editor_frame_while_explicit_frame_zero_is_preserved() {
    use tracing_subscriber::layer::SubscriberExt;

    let (sender, logs) = acacia_console::LogCollector::channel();
    let script_sender = sender.clone();
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        tracing::warn!(target: "acacia::test_frame", "from tracing");
    });
    script_sender.send(acacia_console::LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: Some(0),
        level: acacia_console::LogLevel::Log,
        category: "Gameplay".into(),
        message: "from script frame 0".into(),
        source: acacia_console::LogSource::CSharp {
            file: "Boot.cs".into(),
            line: 9,
        },
        stack_trace: None,
        context_entity: None,
    });

    let mut session = EditorSession::new();
    session.set_console_frame(12);
    crate::logs::LogService::new(logs).drain_into(&mut session, 16);

    let snapshot = session.snapshot();
    let tracing_entry = snapshot
        .console_entries
        .iter()
        .find(|entry| entry.message == "from tracing")
        .expect("tracing entry reached Console");
    assert_eq!(
        tracing_entry.frame,
        Some(12),
        "tracing log without origin frame must be stamped with the editor console frame"
    );
    let script_entry = snapshot
        .console_entries
        .iter()
        .find(|entry| entry.message == "from script frame 0")
        .expect("script frame-0 entry reached Console");
    assert_eq!(
        script_entry.frame,
        Some(0),
        "script log at explicit frame 0 must keep frame 0 even when editor console frame is non-zero"
    );
}
