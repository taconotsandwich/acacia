//! One play session running C# and Rust scripts side by side.
//!
//! `scripted_play` covers the managed path and `native_scripted_play` covers the
//! native one; neither says what happens when a single world authors both on the
//! same node. That combination is where the two attach passes meet: native
//! attach runs first and is single-owner over the authored pending-script fields
//! it recognizes, then the managed attach drains the rest. If either pass over-
//! or under-claimed, one language would silently stop running.
//!
//! Requires the dotnet toolchain and a built `Acacia.Engine` (set
//! `ACACIA_ENGINE_DIR`, or build `dotnet/Acacia/Engine`). The CoreCLR runtime is
//! process-global, so this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! cargo test -p acacia-editor-runtime --test mixed_scripted_play -- --ignored --test-threads=1
//! ```
//!
//! The project it stages enables only C# scripting, so the whole test runs
//! without a GPU: the managed effect is a script field and a transform, and the
//! native effect is a counter read back through the plugin's C ABI.

use std::path::{Path, PathBuf};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

#[path = "support/managed_project.rs"]
mod managed_project_support;
mod native_plugin;

use native_plugin::{build_fixture, probe_for, read_update_count};

/// Where the editor's `BuildScripts` route writes, and where both behaviour
/// manifests land (mirrors `SCRIPTS_DIR` in the crate).
const SCRIPTS_DIR: &str = "build/editor/debug/scripts-native";

const MANAGED_SCRIPT: &str = "ManagedTicker";
const NATIVE_SCRIPT: &str = "script_plugin::Ticker";

/// A C# script with no game logic whose only job is to be observable from this
/// test while a native Rust script runs on the same node: it counts its own
/// ticks into a public field the play snapshot reports back, and moves its
/// transform so the effect is visible in two independent places. Namespaceless
/// so the simple class name is its field-map name.
const MANAGED_TICKER_CS: &str = r#"using System.Numerics;
using Acacia.Engine;

public sealed partial class ManagedTicker : AcaciaScript3D, IUpdate
{
    // One per Update, so a snapshot after N frames reads exactly N.
    public int Ticks = 0;

    // Advances with Ticks, so the managed effect also shows up in the transform.
    public float X = 0f;

    public void Update()
    {
        Ticks++;
        X += 1f;
        Transform3D.LocalPosition = new Vector3(X, 0f, 0f);
    }
}
"#;

/// One node, two scripts, one written in each language.
const WORLD: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000cc"
name = "MixedScripted"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c1"
name = "Both"
dimension = "3d"
order = 0

[node.scripts.ManagedTicker]
Ticks = 0
X = 0.0

[node.scripts."script_plugin::Ticker"]
"#;

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

/// Engine output dir, from `ACACIA_ENGINE_DIR` or the workspace debug build.
fn engine_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("ACACIA_ENGINE_DIR") {
        let dir = PathBuf::from(dir);
        if dir.join("Acacia.Engine.dll").exists() {
            return Some(dir);
        }
    }
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?.parent()?;
    let dir = workspace.join("dotnet/Acacia/Engine/bin/Debug/net10.0");
    dir.join("Acacia.Engine.dll").exists().then_some(dir)
}

fn strict_coreclr_verification() -> bool {
    std::env::var_os("ACACIA_VERIFY_STRICT_CORECLR").is_some()
}

fn skip_or_fail(message: String) {
    if strict_coreclr_verification() {
        panic!("{message}");
    } else {
        eprintln!("skip: {message}");
    }
}

/// Stage a buildable project that declares the native plugin and enables only
/// the C# scripting engine package.
///
/// The scaffold comes from `samples/3d-minimal` because the editor host opens
/// and builds a real project directory, not a synthesized one; its `acacia.toml`
/// is then replaced so the play session needs no renderer.
fn stage_project(project: &Path, plugin_dir: &Path) {
    let _ = std::fs::remove_dir_all(project);
    copy_dir_all(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/3d-minimal"),
        project,
    );
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "mixed-scripted"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "assets/worlds/main.acacia"

[native_plugins]
script_plugin = {{ path = '{}', importers = false }}
"#,
            plugin_dir.display()
        ),
    )
    .unwrap();
    managed_project_support::enable_csharp_scripting(project);
    std::fs::create_dir_all(project.join("assets/scripts")).unwrap();
    std::fs::write(
        project.join("assets/scripts/ManagedTicker.cs"),
        MANAGED_TICKER_CS,
    )
    .unwrap();
    std::fs::write(project.join("assets/worlds/main.acacia"), WORLD).unwrap();
}

/// The managed script's tick counter, as the play snapshot reports it.
fn managed_ticks(world: &NodeFile) -> i64 {
    world.nodes[0]
        .scripts
        .get(MANAGED_SCRIPT)
        .and_then(|fields| fields.get("Ticks"))
        .and_then(|value| value.as_integer())
        .unwrap_or_else(|| {
            panic!(
                "snapshot must report {MANAGED_SCRIPT}.Ticks: {:?}",
                world.nodes[0].scripts
            )
        })
}

#[test]
#[ignore = "requires dotnet + built Acacia.Engine; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn managed_and_native_scripts_run_in_one_session() {
    let Some(_engine) = engine_dir() else {
        skip_or_fail("Acacia.Engine not built and ACACIA_ENGINE_DIR unset".to_string());
        return;
    };
    if std::env::var_os("ACACIA_ENGINE_DIR").is_some() {
        std::env::remove_var("ACACIA_ENGINE_DIR");
    }

    let plugin_dir = build_fixture("mixed")
        .canonicalize()
        .expect("staged fixture dir canonicalizes");
    // A probe handle onto the fixture's process globals; the play session leaks
    // its own load of the same resident image, so both see one set of counters.
    let probe = probe_for(&plugin_dir);

    let project = std::env::temp_dir().join(format!("acacia-rt-mixed-{}", std::process::id()));
    stage_project(&project, &plugin_dir);

    // The editor host owns the C# build; the native plugin is built by cargo
    // above and needs no build step here.
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let opened = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project.display().to_string().into()),
    );
    assert!(opened.is_success(), "open project: {opened:?}");
    let built = host.dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Build.BuildScripts"),
    );
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }

    // The authoring world the editor holds must still carry both script tables:
    // a build that only knows about C# must not drop the Rust attachment.
    let world = session.to_node_file().unwrap();
    let authored = &world.nodes[0].scripts;
    assert!(
        authored.contains_key(MANAGED_SCRIPT) && authored.contains_key(NATIVE_SCRIPT),
        "the authoring world must keep both languages' script tables: {authored:?}"
    );

    let mut backend = RuntimePlayBackend::new();
    let enter = backend.enter(&world, &project).unwrap();
    let logs = || format!("{:?}", enter.logs);
    assert!(
        enter
            .logs
            .iter()
            .any(|log| log.message.contains("Loaded C# scripts")),
        "the managed runtime must load: {}",
        logs()
    );
    assert!(
        enter
            .logs
            .iter()
            .any(|log| log.message.contains("Loaded native plugin 'script-plugin'")),
        "the native plugin must load in the same session: {}",
        logs()
    );
    assert_eq!(
        read_update_count(&probe),
        0,
        "attaching during enter must not tick the native script"
    );

    // Both languages advance on the same stepped frames.
    backend.step(6).unwrap();
    let stepped = backend.snapshot().unwrap();
    assert_eq!(
        managed_ticks(&stepped),
        6,
        "the C# script must run once per stepped frame"
    );
    assert_eq!(
        read_update_count(&probe),
        6,
        "the Rust script must run once per stepped frame, alongside the C# one"
    );
    let x = stepped.nodes[0].transform_3d.as_ref().unwrap().position[0];
    assert!(
        (x - 6.0).abs() < 1e-3,
        "the managed script's transform writes must reach the world, got {x}"
    );

    // Both manifests are written to the one script-output directory, so the
    // editor's attach list can offer scripts from either language.
    let scripts_dir = project.join(SCRIPTS_DIR);
    let native_manifest =
        std::fs::read_to_string(scripts_dir.join("native_behavior_manifest.json"))
            .expect("the native behaviour manifest must be written beside the C# one");
    assert!(
        native_manifest.contains(NATIVE_SCRIPT),
        "the native manifest must list the fixture's scripts: {native_manifest}"
    );
    let managed_manifest = std::fs::read_to_string(scripts_dir.join("behavior_manifest.json"))
        .expect("the C# behaviour manifest must be written by the build");
    assert!(
        managed_manifest.contains(MANAGED_SCRIPT),
        "the C# manifest must list the project's scripts: {managed_manifest}"
    );

    // Leaving and re-entering must rebuild both halves cleanly. The managed side
    // restarts from the authoring world; the native counters are process
    // globals, so they keep climbing from where the first session left them.
    backend.exit().unwrap();
    assert!(!backend.is_active());

    let second = backend.enter(&world, &project).unwrap();
    assert!(
        second
            .logs
            .iter()
            .any(|log| log.message.contains("Loaded C# scripts")),
        "the managed runtime must load again: {:?}",
        second.logs
    );
    assert!(
        second
            .logs
            .iter()
            .any(|log| log.message.contains("Loaded native plugin 'script-plugin'")),
        "the native plugin must load again: {:?}",
        second.logs
    );
    backend.step(2).unwrap();
    assert_eq!(
        managed_ticks(&backend.snapshot().unwrap()),
        2,
        "the second session starts the C# script from the authoring world"
    );
    assert_eq!(
        read_update_count(&probe),
        8,
        "the Rust script keeps ticking in the second session"
    );

    backend.exit().unwrap();
    assert!(!backend.is_active());

    let _ = std::fs::remove_dir_all(&project);
}
