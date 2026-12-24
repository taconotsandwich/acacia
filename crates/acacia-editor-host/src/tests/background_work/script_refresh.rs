use super::*;
use crate::builds::ScriptBuilder;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::project::{BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError};
use acacia_editor::session::{EditorJobStatus, ScriptReloadState};
use acacia_editor::test_play_backend::Backend;
use std::sync::{Arc, Mutex};

const QUIET: Duration = Duration::from_millis(400);

struct Builder {
    failure: Mutex<Option<EditorProjectError>>,
    image_output: Mutex<Option<std::path::PathBuf>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
    requests: Mutex<Vec<bool>>,
    roles: Mutex<Vec<acacia_asset::RuntimeRole>>,
}

impl ScriptBuilder for Builder {
    fn run(
        &self,
        params: &BuildScriptsParams,
        _: &BuildCancelHandle,
        native_changed: bool,
        _: &mut dyn FnMut(&str),
    ) -> Result<BuildOutcome, EditorProjectError> {
        self.requests.lock().unwrap().push(native_changed);
        self.roles.lock().unwrap().push(params.role);
        self.release.lock().unwrap().recv().unwrap();
        if let Some(error) = self.failure.lock().unwrap().take() {
            return Err(error);
        }
        if let Some(path) = self.image_output.lock().unwrap().as_ref() {
            std::fs::write(path, b"fresh image").unwrap();
        }
        Ok(BuildOutcome {
            output_dir: "/tmp/auto-refresh-output".into(),
            editor_metadata: (!params.role.is_server()).then(|| acacia_editor::project::EditorScriptMetadata {
                behaviors: Vec::new(),
                reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                    &Default::default(),
                ),
                descriptor_warning: None,
                descriptor_level: None,
            }),
            info_message: "Built scripts".into(),
            script_assembly_path: Some("/tmp/auto-refresh-output/Game.dll".into()),
        })
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    session: Rc<RefCell<EditorSession>>,
    background: BackgroundWorkCoordinator,
    render: RenderCoordinator,
    play: crate::play_presentation::PlayPresentation,
    events: Rc<EditorEvents>,
    thumbnails: ThumbnailCache<image::RgbaImage>,
    now: Instant,
    saves: u32,
    builder: Arc<Builder>,
    release: std::sync::mpsc::Sender<()>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_native(false)
    }

    fn with_native(native: bool) -> Self {
        Self::with_plugin(native, false)
    }

    /// A project whose native plugin also runs in the editor, which has
    /// never built it.
    fn with_editor_plugin() -> Self {
        Self::with_plugin(true, true)
    }

    fn with_plugin(native: bool, editor: bool) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir_all(root.join("assets/scripts/csharp")).unwrap();
        std::fs::write(root.join("acacia.toml"), "[project]\nname = \"refresh\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-script-cs\"]\n").unwrap();
        std::fs::write(
            root.join("assets/scripts/csharp/Game.csproj"),
            "<Project Sdk=\"Acacia.Sdk\" />",
        )
        .unwrap();
        std::fs::write(root.join("assets/scripts/csharp/Game.cs"), "class Game {}\n").unwrap();
        if native {
            let editor = if editor { ", editor = true" } else { "" };
            std::fs::write(root.join("acacia.toml"), format!("[project]\nname = \"refresh\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-script-cs\", \"acacia-script-rs\"]\n[native_plugins]\ngame = {{ path = \"gameplay\", importers = false{editor} }}\n")).unwrap();
            std::fs::create_dir_all(root.join("gameplay/src")).unwrap();
            std::fs::write(
                root.join("gameplay/Cargo.toml"),
                "[package]\nname = \"game\"\nversion = \"0.1.0\"\n",
            )
            .unwrap();
            std::fs::write(root.join("gameplay/src/lib.rs"), "fn update() {}\n").unwrap();
        }
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("Refresh", root.to_str().unwrap(), "Loaded");
        state.new_world("assets/worlds/main.acacia");
        let mut state = EditorSession::from_state(state).with_launcher(launcher_in(&root.join("user")));
        state.install_play_backend(Backend::default()).unwrap();
        let session = Rc::new(RefCell::new(state));
        let (_, logs) = LogCollector::channel();
        let background = BackgroundWorkCoordinator::new(
            logs,
            Some(Box::new(TestWorldView::new(1, 1))),
            &session.borrow(),
            Rc::new(ProjectWindowCoordinator::from_installed_cli()),
        );
        let (release, released) = std::sync::mpsc::channel();
        let builder = Arc::new(Builder {
            failure: Mutex::new(None),
            image_output: Mutex::new(None),
            release: Mutex::new(released),
            requests: Mutex::new(Vec::new()),
            roles: Mutex::new(Vec::new()),
        });
        background.set_script_builder(builder.clone());
        let render = RenderCoordinator::new(
            Some(VisibleRenderers {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
            }),
            0,
        );
        let events = Rc::new(EditorEvents::default());
        let play = crate::play_presentation::PlayPresentation::new(
            &session,
            &render,
            &Rc::new(RefCell::new(acacia_editor::dock::controller::DockState::new())),
            &events,
        );
        Self {
            temp,
            session,
            background,
            render,
            play,
            events,
            thumbnails: ThumbnailCache::new(|image| image),
            now: Instant::now(),
            saves: 0,
            builder,
            release,
        }
    }

    fn save(&mut self, relative: &str) {
        self.saves += 1;
        let path = self.temp.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("saved {}\n", self.saves)).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + u64::from(self.saves)))
            .unwrap();
    }

    fn tick(&mut self, elapsed: Duration) {
        self.now += elapsed;
        let mut update = self
            .background
            .tick(&mut self.session.borrow_mut(), &self.render, &self.thumbnails, self.now);
        self.background
            .complete_script_builds(&mut update, &self.session, &self.play);
        self.play.complete_build_update(&mut update.builds, None);
    }

    fn builds(&self) -> usize {
        self.session
            .borrow()
            .jobs()
            .iter()
            .filter(|job| job.kind == acacia_editor::session::EditorJobKind::BuildScripts)
            .count()
    }

    fn finish(&mut self) {
        self.release.send(()).unwrap();
        self.background
            .state
            .borrow_mut()
            .as_mut()
            .unwrap()
            .builds
            .join_script_worker();
        self.tick(Duration::ZERO);
    }

    fn save_script(&mut self) {
        self.save("assets/scripts/csharp/Game.cs");
        self.tick(QUIET);
    }
}

#[path = "script_refresh/failures.rs"]
mod failures;
#[path = "script_refresh/native.rs"]
mod native;
#[path = "script_refresh/play_roles.rs"]
mod play_roles;
#[path = "script_refresh/play_wait.rs"]
mod play_wait;
#[path = "script_refresh/preferences.rs"]
mod preferences;
#[path = "script_refresh/running_roles.rs"]
mod running_roles;

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.release.send(());
        self.background.shutdown();
        if self.session.borrow().play_backend_active() {
            self.session.borrow_mut().exit_play_mode().unwrap();
        }
        self.render.shutdown();
    }
}

#[test]
fn csharp_save_starts_one_debounced_build() {
    let mut f = Fixture::new();
    f.save_script();
    assert_eq!(f.builds(), 0);
    f.tick(QUIET - Duration::from_millis(1));
    assert_eq!(f.builds(), 0);
    f.tick(Duration::from_millis(1));
    assert_eq!(f.builds(), 1);
    f.finish();
    f.tick(QUIET * 4);
    assert_eq!(f.builds(), 1);
}

/// Tick without moving the clock until nothing is under way.
fn come_to_rest(f: &mut Fixture) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while f.background.due(f.now) == Some(f.now) {
        assert!(Instant::now() < deadline, "background work did not come to rest");
        std::thread::sleep(Duration::from_millis(2));
        f.tick(Duration::ZERO);
    }
}

#[test]
fn a_script_build_keeps_background_work_due_until_a_tick_took_its_result() {
    let mut f = Fixture::new();
    f.tick(Duration::ZERO);
    come_to_rest(&mut f);
    f.save_script();
    come_to_rest(&mut f);
    assert_eq!(f.builds(), 0, "a save waits out its debounce on the timers alone");

    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    assert_eq!(f.background.due(f.now), Some(f.now), "a build is under way");
    f.tick(Duration::ZERO);
    assert_eq!(f.background.due(f.now), Some(f.now), "a tick that found it running");

    f.finish();
    come_to_rest(&mut f);
    assert!(f.background.due(f.now).is_some_and(|due| due > f.now));
}

#[test]
fn several_saves_in_the_debounce_window_start_one_build() {
    let mut f = Fixture::new();
    for _ in 0..4 {
        f.save_script();
        assert_eq!(f.builds(), 0);
    }
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(f.builds(), 1);
}

#[test]
fn saves_during_a_build_start_exactly_one_more_build() {
    let mut f = Fixture::new();
    f.save_script();
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    for _ in 0..4 {
        f.save_script();
        assert_eq!(f.builds(), 1);
    }
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(f.builds(), 2);
    f.finish();
    f.tick(QUIET * 4);
    assert_eq!(f.builds(), 2);
}

#[test]
fn non_script_saves_and_build_outputs_start_no_builds() {
    let mut f = Fixture::new();
    for path in [
        "assets/image.png",
        "assets/unrelated.cs",
        "assets/scripts/csharp/obj/Generated.cs",
        "assets/scripts/csharp/bin/Generated.cs",
        "caches/scripts/Game.cs",
        "notes.rs",
        "Cargo.toml",
    ] {
        f.save(path);
        f.tick(QUIET * 2);
    }
    assert_eq!(f.builds(), 0);
}

#[test]
fn failed_auto_build_keeps_play_running_and_the_next_save_retries() {
    let mut f = Fixture::new();
    f.session.borrow_mut().enter_play_mode().unwrap();
    *f.builder.failure.lock().unwrap() = Some(EditorProjectError::DotnetBuildFailed("fixture compile error".into()));
    f.save_script();
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert!(f.session.borrow().play_backend_active());
    assert_eq!(
        f.session.borrow().script_reload_state(),
        ScriptReloadState::ReloadFailed
    );
    assert_eq!(f.session.borrow().jobs()[0].status, EditorJobStatus::Failed);
    assert!(
        f.session
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("fixture compile error"))
    );
    f.save_script();
    f.tick(QUIET);
    assert_eq!(f.builds(), 2);
    f.finish();
    assert_eq!(f.session.borrow().jobs()[1].status, EditorJobStatus::Succeeded);
    assert!(f.session.borrow().play_backend_active());
}

#[test]
fn csharp_save_reloads_the_play_child_without_losing_live_field_values() {
    let mut f = Fixture::new();
    f.session.borrow_mut().enter_play_mode().unwrap();
    let mut live = f.session.borrow().play_snapshot().unwrap();
    live.nodes[0].scripts.insert(
        "Game.Counter".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from([(
            "score".into(),
            acacia_binary::Value::Integer(42),
        )])),
    );
    f.session.borrow_mut().exit_play_mode().unwrap();
    let backend = Backend {
        live: Some(live.clone()),
        ..Default::default()
    };
    let reloads = backend.reloads.clone();
    f.session.borrow_mut().install_play_backend(backend).unwrap();
    f.session.borrow_mut().enter_play_mode().unwrap();
    f.save_script();
    f.tick(QUIET);
    assert_eq!(f.builds(), 1);
    f.finish();
    assert_eq!(reloads.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(f.session.borrow().play_snapshot().unwrap(), live);
    assert!(f.session.borrow().play_backend_active());
}

#[test]
fn a_build_of_the_servers_scripts_leaves_saved_edits_to_the_automatic_build() {
    use acacia_asset::RuntimeRole::{Client, Server};
    let mut f = Fixture::with_native(true);
    f.save("gameplay/src/lib.rs");
    f.tick(Duration::ZERO);
    let start = f
        .background
        .start_script_build(&mut f.session.borrow_mut(), BuildRoles::SERVER, false);
    assert!(start.worker_started, "{}", start.result.message);
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 1, "the automatic build waits for the server's");
    f.finish();
    f.tick(QUIET * 2);
    assert_eq!(f.builds(), 2);
    f.finish();
    assert_eq!(*f.builder.roles.lock().unwrap(), [Server, Client]);
    assert_eq!(*f.builder.requests.lock().unwrap(), [false, true]);
    f.tick(QUIET * 4);
    assert_eq!(f.builds(), 2);
}
