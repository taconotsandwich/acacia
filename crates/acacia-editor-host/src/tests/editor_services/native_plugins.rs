use std::{
    ffi::{CStr, c_char},
    path::Path,
    rc::Rc,
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use acacia_project::native_plugins::editor_native;

use super::*;

/// The fixture plugin's `acacia.test_probe` service.
#[repr(C)]
struct ProbeV1 {
    record: extern "C" fn(*const c_char),
    refuse_load: extern "C" fn() -> bool,
}

static PROBE: ProbeV1 = ProbeV1 {
    record,
    refuse_load,
};
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static REFUSE: AtomicBool = AtomicBool::new(false);
static GATE: Mutex<()> = Mutex::new(());

extern "C" fn record(event: *const c_char) {
    // SAFETY: the fixture passes a NUL-terminated string literal.
    let event = unsafe { CStr::from_ptr(event) }.to_string_lossy();
    EVENTS.lock().unwrap().push(event.into_owned());
}

extern "C" fn refuse_load() -> bool {
    REFUSE.load(Ordering::Relaxed)
}

fn fixture_library() -> &'static Path {
    static LIBRARY: OnceLock<PathBuf> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest_dir
            .ancestors()
            .nth(2)
            .expect("acacia-editor-host must live under crates/");
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| workspace.join("target"), |path| workspace.join(path))
            .join("fixture-plugins");
        let output = std::process::Command::new(env!("CARGO"))
            .args(["build", "--locked"])
            .current_dir(manifest_dir.join("tests/fixtures/native-editor-plugin"))
            .env("CARGO_TARGET_DIR", &target)
            .env_remove("CARGO_BUILD_TARGET")
            .output()
            .expect("run cargo build");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        target
            .join("debug")
            .join(acacia_dylib::dylib_filename("native-editor-plugin"))
    })
}

/// The probe is one per process, so these tests run one at a time.
struct Fixture {
    directory: tempfile::TempDir,
    _gate: MutexGuard<'static, ()>,
}

impl Fixture {
    fn new() -> Self {
        let gate = GATE.lock().unwrap_or_else(|error| error.into_inner());
        acacia_dylib::register_service(c"acacia.test_probe", 1, &PROBE);
        EVENTS.lock().unwrap().clear();
        REFUSE.store(false, Ordering::Relaxed);
        Self {
            directory: tempfile::tempdir().unwrap(),
            _gate: gate,
        }
    }

    /// The plugin under a path of its own, as each changed build publishes it.
    fn generation(&self, name: &str) -> PathBuf {
        let directory = self.directory.path().join(name);
        std::fs::create_dir_all(&directory).unwrap();
        let library = directory.join(acacia_dylib::dylib_filename("native-editor-plugin"));
        std::fs::copy(fixture_library(), &library).unwrap();
        library
    }

    fn events(&self) -> Vec<String> {
        std::mem::take(&mut *EVENTS.lock().unwrap())
    }

    /// A project with `sample` opted in, opened in `services`.
    fn project(&self) -> (PathBuf, Rc<EditorServices>) {
        let project = self.directory.path().join("project");
        std::fs::create_dir_all(project.join("plugins/sample")).unwrap();
        std::fs::write(
            project.join("acacia.toml"),
            "[project]\nname = \"native-plugins\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugins/sample\", importers = false, editor = true }\n",
        )
        .unwrap();
        let project = project.canonicalize().unwrap();
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("native-plugins", project.display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        let services = crate::startup::tests::services_for_session(
            acacia_editor::session::EditorSession::from_state(state),
        );
        (project, services)
    }
}

/// What a plugin build publishes for `project`, without running Cargo on a fixture.
fn publish(project: &Path, library: &Path) {
    let image = serde_json::json!({
        "plugins": [{ "key": "sample", "library": library }],
        "project": project,
        "declared": [[
            "sample",
            project.join("plugins/sample"),
            { "default-features": true, "features": [] },
        ]],
    });
    let pointer = editor_native::pointer(project);
    std::fs::create_dir_all(pointer.parent().unwrap()).unwrap();
    std::fs::write(pointer, image.to_string()).unwrap();
}

fn wanted(key: &str, library: &Path) -> EditorNativePlugin {
    EditorNativePlugin {
        key: key.to_owned(),
        library: library.to_owned(),
    }
}

fn native_plugin_console(services: &EditorServices) -> Vec<String> {
    services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "native plugins")
        .map(|entry| entry.message.clone())
        .collect()
}

#[test]
fn a_plugin_runs_until_its_library_changes() {
    let fixture = Fixture::new();
    let first = fixture.generation("first");
    let second = fixture.generation("second");
    let mut plugins = NativePlugins::default();

    assert!(plugins.replace(&[wanted("sample", &first)]).is_empty());
    assert_eq!(fixture.events(), ["load"]);

    assert!(plugins.replace(&[wanted("sample", &first)]).is_empty());
    assert!(fixture.events().is_empty(), "the library did not change");

    assert!(plugins.replace(&[wanted("sample", &second)]).is_empty());
    assert_eq!(
        fixture.events(),
        ["unload", "load"],
        "two copies of a plugin must not run at once"
    );
    assert_eq!(
        plugins.libraries().collect::<Vec<_>>(),
        [("sample", second.as_path())]
    );

    assert!(plugins.replace(&[]).is_empty());
    assert_eq!(fixture.events(), ["unload"]);
    assert_eq!(plugins.libraries().count(), 0);
}

#[test]
fn a_plugin_that_refuses_to_load_stays_out_until_the_next_reload() {
    let fixture = Fixture::new();
    let library = fixture.generation("only");
    let mut plugins = NativePlugins::default();

    REFUSE.store(true, Ordering::Relaxed);
    let failures = plugins.replace(&[wanted("sample", &library)]);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("'sample'"), "{failures:?}");
    assert!(failures[0].contains("refuses to load"), "{failures:?}");
    assert!(fixture.events().is_empty());
    assert_eq!(plugins.libraries().count(), 0);

    REFUSE.store(false, Ordering::Relaxed);
    assert!(plugins.replace(&[wanted("sample", &library)]).is_empty());
    assert_eq!(fixture.events(), ["load"]);

    assert!(plugins.replace(&[]).is_empty());
    fixture.events();
}

#[test]
fn a_second_key_declaring_a_running_plugin_is_reported() {
    let fixture = Fixture::new();
    let first = fixture.generation("first");
    let second = fixture.generation("second");
    let mut plugins = NativePlugins::default();

    let failures = plugins.replace(&[wanted("one", &first), wanted("two", &second)]);

    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("'two'"), "{failures:?}");
    assert_eq!(
        plugins.libraries().collect::<Vec<_>>(),
        [("one", first.as_path())]
    );

    assert!(plugins.replace(&[]).is_empty());
    fixture.events();
}

#[test]
fn the_editor_runs_what_the_project_published_until_extensions_stop() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    let first = fixture.generation("first");
    publish(&project, &first);

    services.replace_native_plugins();
    assert_eq!(fixture.events(), ["load"]);

    publish(&project, &fixture.generation("second"));
    services.replace_native_plugins();
    assert_eq!(fixture.events(), ["unload", "load"]);

    services.shutdown_extensions();
    assert_eq!(fixture.events(), ["unload"]);
    assert_eq!(native_plugin_console(&services), Vec::<String>::new());
}

#[test]
fn an_unbuilt_project_runs_no_plugins_and_reports_nothing() {
    let fixture = Fixture::new();
    let (_project, services) = fixture.project();

    services.replace_native_plugins();

    assert!(fixture.events().is_empty());
    assert_eq!(native_plugin_console(&services), Vec::<String>::new());
}

#[test]
fn an_image_of_other_plugins_is_reported_and_its_plugins_stop() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("first"));
    services.replace_native_plugins();
    assert_eq!(fixture.events(), ["load"]);

    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"native-plugins\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugins/sample\", importers = false, editor = true, default-features = false }\n",
    )
    .unwrap();
    services.replace_native_plugins();

    assert_eq!(fixture.events(), ["unload"]);
    let console = native_plugin_console(&services);
    assert_eq!(console.len(), 1);
    assert!(console[0].contains("rebuild"), "{console:?}");
}
