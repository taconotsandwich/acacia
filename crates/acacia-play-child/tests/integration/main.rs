#![cfg(all(unix, feature = "play-backend"))]

use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_editor_play::{PlayChild, PlayLaunchValue, PlayModeBackend, PlaySessionStart};
use acacia_project::{manifest::ProjectManifest, native_plugins::build_runtime_plugins, play_plan::InstanceView};

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

/// The staged child, because another step's build can replace the one in `target/debug` mid-run.
fn play_child() -> PathBuf {
    let child = std::env::var_os("ACACIA_PLAY_CHILD_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/acacia-dev/play-child-fixture/debug/acacia-play-child")
        });
    assert!(child.is_file(), "stage the compiled play child at {child:?}");
    child
}

// An inspection test enables its package in the project, so it builds only
// with that package's feature: the verifier builds the staged child with
// the same package features as this test.
#[cfg(feature = "editor-package-acacia-behavior")]
mod behavior_inspection;
mod headless;
mod launch_values;
mod native_snapshots;
#[cfg(feature = "editor-package-acacia-persistence")]
mod persistence_saves;
mod server_plan;
#[cfg(feature = "editor-package-acacia-ui")]
mod ui_inspection;

fn world() -> String {
    format!(
        r#"
[node_file]
id = "11000000-0000-0000-0000-000000000000"
name = "project-play-test"
format_version = {node_format}
[[node]]
id = "11000000-0000-0000-0000-000000000001"
name = "First"
dimension = "3d"
[node.scripts."script_first::Countdown"]
[[node]]
id = "11000000-0000-0000-0000-000000000002"
name = "Second"
dimension = "3d"
[node.scripts."script_second::Countdown"]
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn script_source(threshold: u32) -> String {
    format!(
        r#"
use acacia::script::{{script, ScriptCtx, Update}};
#[script]
#[derive(Clone, Default)]
pub struct Countdown {{
    #[field]
    pub ticks: u32,
}}
impl Update for Countdown {{
    fn update(&mut self, cx: &mut ScriptCtx) {{
        self.ticks += 1;
        if self.ticks == {threshold} {{ cx.destroy(cx.entity()); }}
    }}
}}
"#
    )
}

/// Write the crate `name` of the project at `root`, whose scripts are in
/// `source`.
fn write_script_crate(root: &Path, name: &str, source: &str) {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let crate_root = root.join(name);
    std::fs::create_dir_all(crate_root.join("src")).unwrap();
    std::fs::write(crate_root.join("Cargo.toml"), format!(
        "[package]\nname = {name:?}\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\nacacia = {{ path = {:?}, default-features = false, features = [\"std\", \"script\"] }}\n",
        engine.join("acacia").to_str().unwrap()
    )).unwrap();
    std::fs::write(crate_root.join("src/lib.rs"), source).unwrap();
}

/// Record that the project at `root` has nothing to import.
fn write_import_manifest(root: &Path) {
    let mut write = acacia_asset::ProjectImportStore::begin_write(root).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();
}

/// Build the image of `role` in the caller's target folder, when it has one.
/// These fixture builds run one after the other, so they can reuse the
/// caller's compiled engine without a copy of the target tree each.
fn share_target(project: &Path, role: RuntimeRole) {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        let target = PathBuf::from(target).canonicalize().unwrap();
        let image = acacia_project::native_plugins::play_image::role_image_root(project, role);
        std::fs::create_dir_all(&image).unwrap();
        std::os::unix::fs::symlink(target, image.join("target")).unwrap();
    }
}

fn project(root: &Path, first: u32, second: u32) -> PathBuf {
    std::fs::create_dir_all(root).unwrap();
    acacia_project::cargo_workspace::write_default(root, &["script_first", "script_second"]).unwrap();
    for (name, threshold) in [("script_first", first), ("script_second", second)] {
        write_script_crate(root, name, &script_source(threshold));
    }
    std::fs::write(
        root.join("acacia.toml"),
        r#"
[project]
name = "project-play-test"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-script-rs"]
[native_plugins]
first = { path = "script_first", importers = false }
second = { path = "script_second", importers = false }
"#,
    )
    .unwrap();
    write_import_manifest(root);
    root.canonicalize().unwrap()
}

fn build(root: &Path, role: RuntimeRole) {
    let manifest = ProjectManifest::load(root).unwrap();
    build_runtime_plugins(root, &manifest, role, &|| false).unwrap();
}

fn has(backend: &PlayChild, name: &str) -> bool {
    backend
        .snapshot()
        .unwrap()
        .nodes
        .iter()
        .any(|node| node.name.as_ref() == name)
}

/// Compiles real project crates. Run explicitly on the remote build host.
#[test]
#[ignore = "builds two project Play images and exercises real child processes"]
fn multiple_scripts_rebuild_and_project_switch_run_the_selected_code() {
    initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let first = project(&temp.path().join("first"), 2, 4);
    let second = project(&temp.path().join("second"), 5, 6);
    let first_source = first.join("script_first/src/lib.rs");
    std::fs::write(
        &first_source,
        headless::publishing_view(&script_source(2), "first.view"),
    )
    .unwrap();
    for project in [&first, &second] {
        share_target(project, RuntimeRole::Client);
    }
    build(&first, RuntimeRole::Client);
    let image = acacia_project::native_plugins::play_image::ProjectPlayImage::load(&first).unwrap();
    let metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(&image.manifest).unwrap()).unwrap();
    assert_eq!(metadata["scripts"].as_array().unwrap().len(), 2);
    for script in metadata["scripts"].as_array().unwrap() {
        assert_eq!(script["fields"][0]["name"], "ticks");
        assert_eq!(script["fields"][0]["default"], 0);
    }
    let world = acacia_node::parse_node_file(&world()).unwrap();
    let mut backend = PlayChild::new();
    backend.enter(PlaySessionStart::new(&world, &first)).unwrap();
    assert!(
        backend
            .snapshot()
            .unwrap()
            .nodes
            .iter()
            .find(|node| node.name.as_ref() == "First")
            .unwrap()
            .scripts
            .contains_key("script_first::Countdown"),
        "native scripts must remain visible in the live Inspector snapshot"
    );
    backend.step(1).unwrap();
    let snapshot = backend.snapshot().unwrap();
    let first_node = snapshot
        .nodes
        .iter()
        .find(|node| node.name.as_ref() == "First")
        .unwrap();
    assert_eq!(
        first_node.scripts["script_first::Countdown"]["ticks"].as_integer(),
        Some(1)
    );
    backend.step(1).unwrap();
    assert!(!has(&backend, "First"));
    assert!(has(&backend, "Second"));
    backend.exit().unwrap();
    assert!(!backend.is_active());
    native_snapshots::member_fields_reach_the_live_inspector(&first);

    // A headless game takes the rebuilt code as any other does.
    let headless_values = headless::launch_values();
    let headless_game = PlaySessionStart {
        launch_values: &headless_values,
        view: InstanceView::Headless,
        ..PlaySessionStart::new(&world, &first)
    };
    backend.enter(headless_game).unwrap();
    headless::assert_plays_without_a_picture(&mut backend, headless_game, "first.view");
    std::fs::write(
        &first_source,
        headless::publishing_view(&script_source(1), "rebuilt.view"),
    )
    .unwrap();
    build(&first, RuntimeRole::Client);
    let reload = backend.reload_scripts(&first).unwrap();
    assert!(reload.message.contains("Restarted"), "{}", reload.message);
    headless::assert_plays_without_a_picture(&mut backend, headless_game, "rebuilt.view");
    backend.exit().unwrap();

    backend.enter(PlaySessionStart::new(&world, &first)).unwrap();
    backend.step(1).unwrap();
    assert!(!has(&backend, "First"), "rebuild must execute the new callback");
    backend.exit().unwrap();

    build(&second, RuntimeRole::Client);
    backend.enter(PlaySessionStart::new(&world, &second)).unwrap();
    backend.step(2).unwrap();
    assert!(has(&backend, "First"), "switching project must select its own code");
    assert!(has(&backend, "Second"));
    backend.exit().unwrap();

    std::fs::write(&first_source, "invalid Rust").unwrap();
    let before = acacia_project::native_plugins::play_image::ProjectPlayImage::load(&first).unwrap();
    let manifest = ProjectManifest::load(&first).unwrap();
    assert!(build_runtime_plugins(&first, &manifest, RuntimeRole::Client, &|| false).is_err());
    let after = acacia_project::native_plugins::play_image::ProjectPlayImage::load(&first).unwrap();
    assert_eq!(
        before.executable, after.executable,
        "a failed rebuild must not replace the published image"
    );
}

#[test]
#[ignore = "builds managed and Rust scripts and boots CoreCLR in the project child"]
fn managed_and_native_scripts_run_in_one_session() {
    initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = project(temp.path(), 2, 4);
    share_target(&root, RuntimeRole::Client);
    // The crate holding a Rust script also exports a C function for the C# script.
    // What the function returns depends on the plugin's `load` having run.
    let first_source = root.join("script_first/src/lib.rs");
    std::fs::write(
        &first_source,
        format!(
            "{}{}{}",
            script_source(2),
            launch_values::RUST_PROBE,
            r#"
static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn on_load(_host: &acacia::plugin::PluginHost) -> Result<(), String> {
    LOADED.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}
#[unsafe(no_mangle)]
pub extern "C" fn script_first_delta() -> f32 {
    if LOADED.load(std::sync::atomic::Ordering::Relaxed) { 0.5 } else { 0.0 }
}
acacia::plugin::export_plugin! {
    name: "script_first",
    version: "0.0.0",
    exports: [script_first_delta],
    load: on_load,
}
"#
        ),
    )
    .unwrap();
    let manifest_path = root.join("acacia.toml");
    let manifest = std::fs::read_to_string(&manifest_path).unwrap().replace(
        "enabled = [\"acacia-script-rs\"]",
        "enabled = [\"acacia-script-rs\", \"acacia-script-cs\"]",
    );
    std::fs::write(manifest_path, manifest).unwrap();
    std::fs::create_dir_all(root.join("assets/scripts/csharp")).unwrap();
    std::fs::write(
        root.join("assets/scripts/csharp/ManagedMover.cs"),
        r#"
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine;
public sealed partial class ManagedMover : AcaciaScript3D, IUpdate {
    private readonly int _swapProbe = QueueSwapProbe();

    private static int QueueSwapProbe() {
        Events.Send(1);
        return 1;
    }

    [LibraryImport("first")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial float script_first_delta();

    public void Update() {
        var p = Transform3D.LocalPosition;
        p.X += script_first_delta();
        if (Events.Read<int>().Count > 0) p.Y += _swapProbe;
        Transform3D.LocalPosition = p;
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        root.join("assets/scripts/csharp/ManagedLaunchProbe.cs"),
        launch_values::MANAGED_PROBE,
    )
    .unwrap();
    let params = acacia_editor::project::prepare_build_scripts_params(root.to_str().unwrap()).unwrap();
    acacia_editor::project::run_build_scripts_blocking(
        &params,
        &acacia_editor::project::BuildCancelHandle::new(),
        |_| {},
    )
    .unwrap();
    build(&root, RuntimeRole::Client);
    let world = acacia_node::parse_node_file(
        &world()
            .replace(
                "[node.scripts.\"script_first::Countdown\"]",
                "[node.scripts.\"script_first::Countdown\"]\n[node.scripts.ManagedMover]",
            )
            .replace(
                "[node.scripts.\"script_second::Countdown\"]",
                "[node.scripts.\"script_second::Countdown\"]\n\
                 [node.scripts.\"script_first::LaunchProbe\"]\n[node.scripts.ManagedLaunchProbe]",
            ),
    )
    .unwrap();
    let given = [PlayLaunchValue::new("net.connect", "127.0.0.1:7777")];
    let mut backend = PlayChild::new();
    let mut said = backend
        .enter(PlaySessionStart {
            launch_values: &given,
            ..PlaySessionStart::new(&world, &root)
        })
        .unwrap();
    launch_values::add(&mut said, backend.step(1).unwrap());
    launch_values::assert_both_probes_read(&said, "127.0.0.1:7777");
    let snapshot = backend.snapshot().unwrap();
    let first = snapshot
        .nodes
        .iter()
        .find(|node| node.name.as_ref() == "First")
        .unwrap();
    assert!(
        (first.transform_3d.as_ref().unwrap().position[0] - 0.5).abs() < 1e-5,
        "C# must reach the loaded C export of the crate linked into this image"
    );
    assert!(
        first.transform_3d.as_ref().unwrap().position[1] > 0.0,
        "the swap callback must complete Events.Swap before managed Update"
    );

    // Only C# reloads here, so the Rust scripts' process and state stay as they are.
    let reload = backend.reload_scripts(&root).unwrap();
    assert!(
        !reload.message.contains("Restarted"),
        "a project having Rust scripts must not turn a C# reload into a restart: {}",
        reload.message
    );
    backend.step(1).unwrap();
    assert!(
        !has(&backend, "First"),
        "Rust and C# must both execute on the same entity"
    );
    assert!(has(&backend, "Second"));

    // New Rust code starts the child again, and the game in it is given the
    // values the first one was.
    let source = std::fs::read_to_string(&first_source).unwrap();
    std::fs::write(&first_source, source.replace("a Rust line", "a rebuilt Rust line")).unwrap();
    build(&root, RuntimeRole::Client);
    let reload = backend.reload_scripts(&root).unwrap();
    assert!(reload.message.contains("Restarted"), "{}", reload.message);
    launch_values::assert_both_probes_read(&backend.step(1).unwrap(), "127.0.0.1:7777");

    backend.exit().unwrap();
    launch_values::assert_stderr_has_each_line_once(&backend.take_stderr_logs());
}

#[test]
fn play_child_warning_reaches_parent_stderr_while_ipc_stays_intact() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Command, Stdio};

    use acacia_editor_play::ipc::{Request, RequestEnvelope, Response, ResponseEnvelope, decode, encode};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"play-logging-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let settings_dir = root.join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    let unknown_settings = settings_dir.join("unknown_provider.acaciadata");
    std::fs::write(&unknown_settings, "value = 1\n").unwrap();
    write_import_manifest(root);
    let root = root.canonicalize().unwrap();

    let world = acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "44000000-0000-0000-0000-000000000000"
name = "play-logging-world"
format_version = {node_format}
[[node]]
id = "44000000-0000-0000-0000-000000000001"
name = "WarnNode"
dimension = "3d"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    ))
    .unwrap();

    let mut child = Command::new(play_child())
        .env_remove("RUST_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut stderr = child.stderr.take().unwrap();

    let send = |stdin: &mut std::process::ChildStdin,
                stdout: &mut BufReader<std::process::ChildStdout>,
                id: u64,
                request: Request|
     -> ResponseEnvelope {
        let frame = encode(&RequestEnvelope::call(id, request)).unwrap();
        stdin.write_all(frame.as_bytes()).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        let read = stdout.read_line(&mut line).unwrap();
        assert!(read > 0, "play child closed stdout before answering request {id}");
        let envelope: ResponseEnvelope =
            decode(&line).unwrap_or_else(|error| panic!("corrupt IPC stdout line {line:?}: {error}"));
        assert_eq!(envelope.id, Some(id));
        envelope
    };

    let warned = send(
        &mut stdin,
        &mut stdout,
        1,
        Request::Enter {
            world: world.clone(),
            project_root: root.clone(),
            launch_values: Vec::new(),
            unloaded_components: Vec::new(),
        },
    );
    assert!(
        matches!(warned.response, Response::Entered { result: Err(_), .. }),
        "{warned:?}"
    );

    std::fs::remove_file(root.join("settings/project/unknown_provider.acaciadata")).unwrap();
    let entered = send(
        &mut stdin,
        &mut stdout,
        2,
        Request::Enter {
            world,
            project_root: root,
            launch_values: Vec::new(),
            unloaded_components: Vec::new(),
        },
    );
    assert!(
        matches!(entered.response, Response::Entered { result: Ok(_), .. }),
        "{entered:?}"
    );

    let snapped = send(&mut stdin, &mut stdout, 3, Request::Snapshot);
    match snapped.response {
        Response::Snapshot(Ok(snapshot)) => {
            assert!(
                snapshot.nodes.iter().any(|node| node.name.as_ref() == "WarnNode"),
                "{snapshot:?}"
            );
        }
        other => panic!("unexpected snapshot response: {other:?}"),
    }

    let shutdown = send(&mut stdin, &mut stdout, 4, Request::Shutdown);
    assert!(matches!(shutdown.response, Response::ShutdownAck), "{shutdown:?}");
    drop(stdin);

    let mut trailing = String::new();
    stdout.read_to_string(&mut trailing).unwrap();
    assert!(trailing.is_empty(), "unexpected trailing stdout: {trailing:?}");

    let status = child.wait().unwrap();
    let mut stderr_text = String::new();
    stderr.read_to_string(&mut stderr_text).unwrap();
    assert!(status.success(), "play child exited {status}: {stderr_text}");
    assert!(
        stderr_text.contains("Cannot load settings 'unknown_provider'"),
        "expected play child warning on stderr: {stderr_text}"
    );
    assert!(
        !stderr_text.contains("\x1b["),
        "piped stderr should not emit ANSI: {stderr_text}"
    );
}
