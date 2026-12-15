use super::*;
use crate::test_support::editor_events::Recorder;
use acacia_editor::test_play_backend::{Backend, session};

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

    assert_eq!(
        code.take(),
        [
            EditorEvent::SelectionChanged {
                previous: Vec::new(),
                current: vec![node],
            }
            .to_json(),
            EditorEvent::UndoChanged.to_json(),
        ]
    );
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
        ["worldChanged", "hierarchyChanged", "selectionChanged", "undoChanged"]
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
        events.raise_package_event("tilemap3dBrushChanged"),
        "a known kind is raised even before code connects"
    );
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    events.deliver(&session);
    assert!(code.take().is_empty(), "unconnected raises are not kept");

    assert!(events.raise_package_event("terrain2dPointSelectionChanged"));
    assert!(events.raise_package_event("tilemap3dBrushChanged"));
    assert!(!events.raise_package_event("hierarchyChanged"));
    assert!(!events.raise_package_event("tilemap3dBrush"));
    events.deliver(&session);
    assert_eq!(
        code.take(),
        [
            EditorEvent::Terrain2DPointSelectionChanged.to_json(),
            EditorEvent::Tilemap3DBrushChanged.to_json(),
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
        .into_iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| entry.message)
        .collect();
    assert_eq!(
        messages,
        [
            "Editor exitingPlayMode hooks failed: the hook threw",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor events could not reach the editor code: the session is gone",
            "Editor menu validators could not be read: a validator threw",
        ]
    );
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
    PlayerBuildReport {
        build: web_build(),
        result: acacia_editor_protocol::build::BuildResultKind::Failed,
        duration: std::time::Duration::from_millis(1500),
        errors: vec!["link failed".into()],
    }
}

fn build_console(session: &RefCell<EditorSession>) -> Vec<String> {
    session
        .borrow()
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| entry.source == "build")
        .map(|entry| entry.message)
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
        Err(crate::editor_events::BuildPreprocessError::ProcessorFailed(ref message)) if message == "first"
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
            "buildStarted",
            "buildFinished"
        ]
    );
    let build = web_build().to_json();
    assert_eq!(heard[4], serde_json::json!({ "kind": "buildStarted", "build": build }));
    assert_eq!(
        heard[5],
        serde_json::json!({
            "kind": "buildFinished",
            "build": build,
            "result": "failed",
            "durationMs": 1500,
            "errors": ["link failed"],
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
        .into_iter()
        .filter(|entry| entry.source == "assets")
        .map(|entry| entry.message)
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
