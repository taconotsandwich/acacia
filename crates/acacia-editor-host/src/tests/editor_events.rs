use super::*;
use acacia_editor::test_play_backend::{Backend, session};

/// Editor code that writes down what it hears: each hook with the play
/// mode it ran in, and each event as the JSON the managed code receives. Its
/// validators disable the commands in `disabled`, and it counts the reads.
/// Each build stage it runs is written down as its JSON plus the number of
/// jobs, or null when a session borrow was held; the processors in
/// `build_failures` throw. Each asset postprocess is written down the same
/// way, and the postprocessors in `asset_failures` throw.
pub(crate) struct Recorder {
    session: Rc<RefCell<EditorSession>>,
    heard: RefCell<Vec<String>>,
    disabled: RefCell<Vec<String>>,
    menu_reads: Cell<usize>,
    build_failures: RefCell<Vec<String>>,
    asset_failures: RefCell<Vec<String>>,
    fail: bool,
}

impl Recorder {
    pub(crate) fn new(session: &Rc<RefCell<EditorSession>>) -> Rc<Self> {
        Rc::new(Self::with_failures(session, false))
    }

    fn with_failures(session: &Rc<RefCell<EditorSession>>, fail: bool) -> Self {
        Self {
            session: Rc::clone(session),
            heard: RefCell::default(),
            disabled: RefCell::default(),
            menu_reads: Cell::new(0),
            build_failures: RefCell::default(),
            asset_failures: RefCell::default(),
            fail,
        }
    }

    pub(crate) fn take(&self) -> Vec<String> {
        self.heard.take()
    }

    fn disable(&self, commands: &[&str]) {
        *self.disabled.borrow_mut() = commands.iter().map(|id| id.to_string()).collect();
    }

    pub(crate) fn fail_builds(&self, failures: &[&str]) {
        *self.build_failures.borrow_mut() =
            failures.iter().map(|failure| failure.to_string()).collect();
    }

    pub(crate) fn fail_assets(&self, failures: &[&str]) {
        *self.asset_failures.borrow_mut() =
            failures.iter().map(|failure| failure.to_string()).collect();
    }

    fn jobs(&self) -> serde_json::Value {
        self.session
            .try_borrow_mut()
            .map_or(serde_json::Value::Null, |session| {
                session.jobs().len().into()
            })
    }
}

impl EditorCode for Recorder {
    fn run_hooks(&self, hook: PlayModeHook) -> Result<(), String> {
        let mode = self
            .session
            .borrow()
            .play_session_state()
            .editor_mode_name();
        self.heard
            .borrow_mut()
            .push(format!("hook {} in {mode}", hook.name()));
        if self.fail {
            return Err("the hook threw".into());
        }
        Ok(())
    }

    fn raise(&self, event: &EditorEvent) -> Result<(), String> {
        self.heard.borrow_mut().push(event.to_json());
        if self.fail {
            return Err("the session is gone".into());
        }
        Ok(())
    }

    fn disabled_commands(&self) -> Result<Vec<String>, String> {
        self.menu_reads.set(self.menu_reads.get() + 1);
        if self.fail {
            return Err("a validator threw".into());
        }
        Ok(self.disabled.borrow().clone())
    }

    fn run_build_processors(&self, stage: &BuildStage) -> Result<Vec<String>, String> {
        let mut heard: serde_json::Value = serde_json::from_str(&stage.to_json()).unwrap();
        heard["jobs"] = self.jobs();
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err("the session is gone".into());
        }
        Ok(self.build_failures.borrow().clone())
    }

    fn run_asset_postprocessors(
        &self,
        changes: &ImportedAssetChanges,
    ) -> Result<Vec<String>, String> {
        let heard = serde_json::json!({
            "stage": "postprocessAllAssets",
            "changes": asset_changes_json(changes),
            "jobs": self.jobs(),
        });
        self.heard.borrow_mut().push(heard.to_string());
        if self.fail {
            return Err("the session is gone".into());
        }
        Ok(self.asset_failures.borrow().clone())
    }
}

fn editor() -> Rc<RefCell<EditorSession>> {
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
    assert!(heard.iter().any(
        |event| serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"]
            == "hierarchyChanged"
    ));
    session
        .borrow_mut()
        .set_node_transform(&node, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [1.0; 3]);
    events.deliver(&session);
    assert!(!code.take().iter().any(|event| {
        serde_json::from_str::<serde_json::Value>(event).unwrap()["kind"] == "hierarchyChanged"
    }));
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
        [
            "worldChanged",
            "hierarchyChanged",
            "selectionChanged",
            "undoChanged"
        ]
    );
    assert!(
        heard[0].contains("assets/worlds/second.acacia"),
        "{heard:?}"
    );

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
    PlayerBuild::new(
        acacia_engine_packages::platform_build_target("web").unwrap(),
        "release",
    )
}

fn failed_web_build() -> PlayerBuildReport {
    PlayerBuildReport {
        build: web_build(),
        result: crate::builds::PlayerBuildResult::Failed,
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
    assert_eq!(
        events.preprocess_build(&web_build()),
        Ok(()),
        "with no code there is nothing to run"
    );

    let code = Recorder::new(&session);
    code.fail_builds(&["first", "second"]);
    events.connect(code.clone(), &session.borrow());
    assert_eq!(events.preprocess_build(&web_build()), Err("first".into()));
    let heard: serde_json::Value = serde_json::from_str(&code.take()[0]).unwrap();
    assert_eq!(
        heard,
        serde_json::json!({
            "stage": "preprocess",
            "build": web_build().to_json(),
            "jobs": 0,
        })
    );

    events.connect(
        Rc::new(Recorder::with_failures(&session, true)),
        &session.borrow(),
    );
    assert_eq!(
        events.preprocess_build(&web_build()),
        Err("Build preprocessors could not run: the session is gone".into())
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
    assert_eq!(
        heard[4],
        serde_json::json!({ "kind": "buildStarted", "build": build })
    );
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

    events.connect(
        Rc::new(Recorder::with_failures(&session, true)),
        &session.borrow(),
    );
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

    events.connect(
        Rc::new(Recorder::with_failures(&session, true)),
        &session.borrow(),
    );
    events.postprocess_assets(changes, &session);
    assert_eq!(
        asset_console(&session).last().unwrap(),
        "Asset postprocessors could not run: the session is gone"
    );
}
