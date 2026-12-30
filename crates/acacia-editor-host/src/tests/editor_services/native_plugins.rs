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

#[path = "native_plugins/managed.rs"]
mod managed;

/// The fixture plugin's `acacia.test_probe` service.
#[repr(C)]
struct ProbeV1 {
    record: extern "C" fn(*const c_char),
    report: extern "C" fn(*const c_char),
    refuse_load: extern "C" fn() -> bool,
}

static PROBE: ProbeV1 = ProbeV1 {
    record,
    report,
    refuse_load,
};
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static REPORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static REFUSE: AtomicBool = AtomicBool::new(false);
static GATE: Mutex<()> = Mutex::new(());

extern "C" fn record(event: *const c_char) {
    // SAFETY: the fixture passes a NUL-terminated string literal.
    let event = unsafe { CStr::from_ptr(event) }.to_string_lossy();
    EVENTS.lock().unwrap().push(event.into_owned());
}

extern "C" fn report(message: *const c_char) {
    // SAFETY: the fixture passes a NUL-terminated string that outlives this call.
    let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    REPORTS.lock().unwrap().push(message.into_owned());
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
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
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
        REPORTS.lock().unwrap().clear();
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

    fn reports(&self) -> Vec<String> {
        std::mem::take(&mut *REPORTS.lock().unwrap())
    }

    /// A project with `sample` opted in, opened in `services`.
    fn project(&self) -> (PathBuf, Rc<EditorServices>) {
        crate::initialize_editor_registry();
        let project = self.directory.path().join("project");
        std::fs::create_dir_all(project.join("plugins/sample")).unwrap();
        std::fs::write(
            project.join("native-plugins.acaprj"),
            "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugins/sample\", editor = true }\n",
        )
        .unwrap();
        let project = project.canonicalize().unwrap();
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("native-plugins", project.display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        let services = crate::editor_services::fixture::services_for_session(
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
        "declared": [{
            "kind": "crate",
            "key": "sample",
            "path": project.join("plugins/sample"),
            "features": { "default-features": true, "features": [] },
        }],
    });
    let pointer = editor_native::pointer(project);
    std::fs::create_dir_all(pointer.parent().unwrap()).unwrap();
    std::fs::write(pointer, image.to_string()).unwrap();
}

fn running(plugins: &NativePlugins) -> Vec<(String, PathBuf)> {
    plugins
        .libraries()
        .into_iter()
        .map(|(key, library)| (key, PathBuf::from(library)))
        .collect()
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
    assert_eq!(running(&plugins), [("sample".to_owned(), second.clone())]);

    assert!(plugins.replace(&[]).is_empty());
    assert_eq!(fixture.events(), ["unload"]);
    assert!(plugins.libraries().is_empty());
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
    assert!(plugins.libraries().is_empty());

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
    assert_eq!(running(&plugins), [("one".to_owned(), first.clone())]);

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
        project.join("native-plugins.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nsample = { path = \"plugins/sample\", editor = true, default-features = false }\n",
    )
    .unwrap();
    services.replace_native_plugins();

    assert_eq!(fixture.events(), ["unload"]);
    let console = native_plugin_console(&services);
    assert_eq!(console.len(), 1);
    assert!(console[0].contains("rebuild"), "{console:?}");
}

#[test]
fn a_plugin_registers_during_load_and_calls_the_editor_from_its_command() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("only"));

    {
        let _host = services.extension_scope();
        services.replace_native_plugins();
    }
    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();

    assert_eq!(
        fixture.reports(),
        [
            "call in load status=-1",
            "unknown event status=-1",
            "duplicate command status=-1",
        ]
    );
    assert!(
        services
            .managed_editor
            .borrow()
            .menu_items
            .iter()
            .any(|item| item.path == "Fixture/Native Ping" && item.command_id == "fixture.native.ping")
    );

    services.execute_extension_command("fixture.native.ping").unwrap();

    let reports = fixture.reports();
    assert_eq!(reports.len(), 5, "{reports:?}");
    assert_eq!(reports[0], "ping user=7");
    assert!(
        reports[1].starts_with("call status=0 {") && reports[1].contains("\"state\""),
        "{reports:?}"
    );
    assert_eq!(reports[2], "unknown api status=-1");
    assert_eq!(reports[3], "late subscribe status=-1");
    assert_eq!(reports[4], "off-thread call status=-1");

    services.stop_native_plugins();
    assert_eq!(fixture.reports(), ["call in unload status=-1"]);
    let error = services.execute_extension_command("fixture.native.ping").unwrap_err();
    assert!(
        matches!(
            &error,
            crate::editor_services::ExtensionServiceError::NativeCommandUnloaded { id }
                if id == "fixture.native.ping"
        ),
        "{error}"
    );
}

#[test]
fn a_plugin_hears_the_events_it_subscribed_to_until_it_unloads() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("only"));
    let change_selection = || {
        let _host = services.extension_scope();
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
        services.deliver_editor_events();
    };

    services.replace_native_plugins();
    services
        .install_extensions(LoadedEditorDeclarations::default())
        .unwrap();
    fixture.reports();

    change_selection();
    let reports = fixture.reports();
    assert_eq!(reports.len(), 3, "{reports:?}");
    let parse_report = |line: &str, prefix: &str| -> serde_json::Value {
        let json = line.strip_prefix(prefix).expect(line);
        serde_json::from_str(json).expect(line)
    };
    let hierarchy = parse_report(&reports[0], "event user=7 ");
    assert_eq!(hierarchy["kind"], "hierarchyChanged");
    assert_eq!(hierarchy["added"].as_array().map(Vec::len), Some(1));
    assert_eq!(hierarchy["removed"], serde_json::json!([]));
    assert_eq!(hierarchy["modified"], serde_json::json!([]));
    let selection = parse_report(&reports[1], "event user=5 ");
    assert_eq!(selection["kind"], "selectionChanged");
    let undo = parse_report(&reports[2], "event user=8 ");
    assert_eq!(undo["kind"], "undoChanged");
    assert_eq!(undo["canUndo"], true);
    assert_eq!(undo["canRedo"], false);
    assert_eq!(undo["nextUndoLabel"], "Create node Node");
    assert_eq!(undo["nextRedoLabel"], serde_json::Value::Null);

    {
        let _host = services.extension_scope();
        assert!(
            services
                .session()
                .borrow_mut()
                .new_world(Some("assets/worlds/other.acacia".into()))
                .is_success()
        );
        services.deliver_editor_events();
    }
    let world_reports = fixture.reports();
    let world = world_reports
        .iter()
        .find_map(|line| line.strip_prefix("event user=6 "))
        .map(|json| serde_json::from_str::<serde_json::Value>(json).unwrap())
        .expect("native plugin must receive worldChanged");
    assert!(world.get("path").is_none(), "legacy path field must be absent: {world}");
    assert_eq!(world["previousPath"], "assets/worlds/main.acacia");
    assert_eq!(world["currentPath"], "assets/worlds/other.acacia");

    services.shutdown_extensions();
    fixture.reports();
    change_selection();
    assert_eq!(fixture.reports(), Vec::<String>::new());
}

#[test]
fn a_command_that_clashes_with_editor_code_is_reported_and_left_out() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("only"));
    services.replace_native_plugins();
    let document = crate::managed_editor::ManagedEditorDeclarations {
        commands: vec![acacia_script_manifest::editor::CommandDeclaration {
            id: "fixture.native.ping".to_owned(),
            display_name: "Taken".to_owned(),
            category: "Fixture".to_owned(),
            description: String::new(),
        }],
        ..Default::default()
    };

    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            document,
            ExtensionProvider::Linked,
        ))
        .unwrap();

    assert_eq!(
        services.extension_invocations.borrow().command("fixture.native.ping"),
        Ok(ExtensionProvider::Linked)
    );
    let console = native_plugin_console(&services);
    assert_eq!(console.len(), 1, "{console:?}");
    assert!(console[0].contains("fixture.native.ping"), "{console:?}");
    fixture.reports();
}

#[test]
fn a_reload_keeps_what_an_unchanged_plugin_registered() {
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("only"));

    for _ in 0..2 {
        services.replace_native_plugins();
        services
            .install_extensions(LoadedEditorDeclarations::default())
            .unwrap();
    }

    assert_eq!(fixture.events(), ["load"]);
    services.execute_extension_command("fixture.native.ping").unwrap();
    assert_eq!(
        services
            .managed_editor
            .borrow()
            .commands
            .iter()
            .filter(|command| command.id == "fixture.native.ping")
            .count(),
        1
    );
    assert_eq!(native_plugin_console(&services), Vec::<String>::new());
    fixture.reports();
}

/// Another build of `library`, in place.
fn rebuild(library: &Path) {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("codesign")
            .args(["--force", "--sign", "-", "--identifier", "acacia.another-build"])
            .arg(library)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::io::Write;
        std::fs::File::options()
            .append(true)
            .open(library)
            .unwrap()
            .write_all(&[0])
            .unwrap();
    }
}

#[test]
fn a_built_library_runs_in_the_editor_until_it_is_replaced() {
    use acacia_project::native_plugins::TARGET_TRIPLE;

    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    let file = acacia_dylib::dylib_filename("native-editor-plugin");
    std::fs::write(
        project.join("native-plugins.acaprj"),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nnative-editor-plugin = {{ editor = true, library = {{ {TARGET_TRIPLE} = \"plugins/{file}\" }} }}\n"
        ),
    )
    .unwrap();
    let library = project.join("plugins").join(&file);
    std::fs::copy(fixture_library(), &library).unwrap();
    let build = || {
        let manifest = acacia_project::manifest::ProjectManifest::load(&project).unwrap();
        editor_native::build(&project, &manifest, &|| false)
            .unwrap()
            .unwrap()
            .plugins
            .remove(0)
            .library
    };

    let first = build();
    assert_ne!(first, library, "the editor runs a snapshot of the library");
    assert_eq!(
        services.replace_native_plugins(),
        std::collections::BTreeMap::from([("native-editor-plugin".to_owned(), first.display().to_string())])
    );
    assert_eq!(fixture.events(), ["load"]);

    rebuild(&library);
    services.replace_native_plugins();
    assert_eq!(fixture.events(), ["unload"]);
    let console = native_plugin_console(&services);
    assert_eq!(console.len(), 1, "{console:?}");
    assert!(console[0].contains("rebuild"), "{console:?}");

    let second = build();
    assert_ne!(second, first);
    services.replace_native_plugins();
    assert_eq!(fixture.events(), ["load"]);

    services.shutdown_extensions();
    assert_eq!(fixture.events(), ["unload"]);
    fixture.reports();
}

#[test]
fn extension_events_stay_disconnected_when_no_plugin_has_subscriptions() {
    let fixture = Fixture::new();
    let (_project, services) = fixture.project();
    services
        .install_extensions(crate::managed_editor::LoadedEditorDeclarations::default())
        .expect("install empty declarations");
    assert!(!services.editor_events.deliver(services.session()));
    services.shutdown_extensions();
}

#[cfg(unix)]
#[test]
fn control_socket_executes_linked_and_native_commands_with_host_scope() {
    use acacia_editor_protocol::{decode_response, encode_request, routes::api};
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        time::Duration,
    };

    let fixture = Fixture::new();
    crate::initialize_editor_registry();
    let project = fixture.directory.path().join("socket-project");
    std::fs::create_dir_all(project.join("plugins/sample")).unwrap();
    std::fs::write(
        project.join("native-plugins.acaprj"),
        "[project]\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n\
         [native_plugins]\nsample = { path = \"plugins/sample\", editor = true }\n",
    )
    .unwrap();
    std::fs::write(project.join("fixture-parts"), "commands\n").unwrap();
    let project = project.canonicalize().unwrap();
    publish(&project, &fixture.generation("only"));

    let socket_path = fixture.directory.path().join("editor.sock");
    let project_for_thread = project.clone();
    let thread = crate::session_thread::SessionThread::spawn_services(move || {
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("native-plugins", project_for_thread.display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        let services = crate::editor_services::fixture::services_for_session(
            acacia_editor::session::EditorSession::from_state(state),
        );
        {
            let _init = services.extension_scope();
            services.replace_native_plugins();
            let linked = crate::managed_editor::LinkedDeclarations::of(
                services.linked_editor.as_deref().unwrap(),
                [crate::editor_services::rust_extensions::linked_tests::FIXTURE_PLUGIN.to_owned()].into(),
            )
            .unwrap();
            let mut loaded = crate::managed_editor::LoadedEditorDeclarations::from_provider(
                linked.document.clone(),
                ExtensionProvider::Linked,
            );
            loaded.linked_plugins = linked.plugins;
            loaded.linked_document = Some(linked.document);
            services.install_extensions(loaded).unwrap();
        }
        Ok(Rc::try_unwrap(services).unwrap_or_else(|_| panic!("sole owner on session thread")))
    })
    .unwrap();
    let handle = thread.handle();
    let server = handle.start_control(socket_path.clone()).unwrap();
    let mut stream = UnixStream::connect(&socket_path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut exchange = |request: acacia_editor_protocol::EditorHostRequest| {
        writeln!(stream, "{}", encode_request(&request).unwrap()).unwrap();
        let mut line = String::new();
        BufReader::new(&mut stream).read_line(&mut line).unwrap();
        decode_response(&line).unwrap()
    };
    let mut run_command = |command_id: &str| {
        let submitted = exchange(
            acacia_editor_protocol::agentic::request(
                api::AGENTIC_RUN,
                serde_json::json!({
                    "operation": api::EDITOR_WINDOW_COMMANDS_EXECUTE,
                    "args": { "commandId": command_id },
                }),
            )
            .unwrap(),
        );
        assert!(submitted.is_success(), "{submitted:?}");
        let job_id = serde_json::to_value(submitted.value).unwrap()["jobId"].clone();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let observed = exchange(
                acacia_editor_protocol::agentic::request(api::AGENTIC_OBSERVE, serde_json::json!({ "jobId": job_id }))
                    .unwrap(),
            );
            assert!(observed.is_success(), "{observed:?}");
            let job = serde_json::to_value(observed.value).unwrap()["job"].clone();
            if job["status"] == "succeeded" {
                return job;
            }
            assert!(matches!(job["status"].as_str(), Some("queued" | "running")), "{job}");
            assert!(std::time::Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    // Discard plugin load reports so we only inspect what the socket commands record.
    let _ = fixture.reports();

    // Neither call holds `extension_scope()` in this test; `SessionThread` provides it.
    let linked_job = run_command("menu:Fixture/Rust Relay");
    assert_eq!(linked_job["status"], "succeeded", "{linked_job}");

    let native_job = run_command("fixture.native.ping");
    assert_eq!(native_job["status"], "succeeded", "{native_job}");

    let linked_calls: Vec<String> = std::fs::read_to_string(project.join("calls.txt"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        linked_calls.iter().any(|line| line == "first:shortcut"),
        "linked command's host callback must run under SessionThread's HostScope: {linked_calls:?}"
    );
    let reports = fixture.reports();
    assert!(
        reports
            .iter()
            .any(|line| line.starts_with("call status=0 {") && line.contains("\"state\"")),
        "native command's host callback must succeed under SessionThread's HostScope: {reports:?}"
    );

    drop(stream);
    drop(server);
    thread.stop().unwrap();
}
