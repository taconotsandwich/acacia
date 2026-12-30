//! End-to-end C# script execution in headless editor play mode.
//!
//! Requires the dotnet toolchain. The CoreCLR runtime is process-global, so
//! this is `#[ignore]`d and must be run alone:
//!
//! ```text
//! cargo test -p acacia-editor-runtime --test scripted_play -- --ignored --test-threads=1
//! ```
//!
//! Leave `ACACIA_ENGINE_DIR` unset and the editor builds the checkout's
//! engine, source generator and weaver. Set, it is the only source of them,
//! so it names a folder that holds the engine and the weaver: the managed
//! folder of a headed bundle `just bundle build` staged,
//! `target/dev-bundle/acacia-<platform>/lib/dotnet`
//! (`target/dev-app.noindex/acacia.app/Contents/lib/dotnet` on macOS).
//!
//! The crate's `build.rs` exports the `acacia_*` FFI symbols into this test
//! binary's dynamic symbol table so managed `[DllImport("acacia_ffi")]` resolves.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use acacia_editor::session::EditorSession;
use acacia_editor_play::{PlayLogLevel, PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;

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

fn copy_scaffold_project(dst: &Path) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal");
    copy_dir_all(&fixture, dst);
    let path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&dst)).unwrap();
    let mut manifest: toml::Value = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    manifest["engine"]["packages"]["enabled"] =
        toml::Value::Array(vec![toml::Value::String("acacia-script-cs".into())]);
    std::fs::write(path, toml::to_string_pretty(&manifest).unwrap()).unwrap();
}

/// Why `ACACIA_ENGINE_DIR` cannot run the test, if it is set: it is then the
/// only source of the engine and the weaver the editor's script build reads,
/// so it must hold both. Unset, the editor builds the checkout's.
fn engine_dir_problem() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("ACACIA_ENGINE_DIR").filter(|dir| !dir.is_empty())?);
    ["Acacia.Engine.dll", "Acacia.Weaver.dll"]
        .into_iter()
        .find(|file| !dir.join(file).is_file())
        .map(|file| format!("ACACIA_ENGINE_DIR names {}, which holds no {file}", dir.display()))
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

/// Collects the message of every log event of the thread it is the default
/// subscriber of.
#[derive(Clone, Default)]
struct LogLines(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for LogLines {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message<'a>(&'a mut Vec<String>);
        impl tracing::field::Visit for Message<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0.push(format!("{value:?}"));
                }
            }
        }
        event.record(&mut Message(&mut self.0.lock().unwrap()));
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

#[test]
#[ignore = "requires dotnet; CoreCLR is process-global (run with --ignored --test-threads=1)"]
fn coreclr_script_executes_and_mutates_transform() {
    initialize_editor_registry();
    if let Some(problem) = engine_dir_problem() {
        skip_or_fail(problem);
        return;
    }

    // Stage a buildable project, add a deterministic progress script, and
    // point a node at it.
    let project = std::env::temp_dir().join(format!("acacia-rt-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    copy_scaffold_project(&project);
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();

    std::fs::write(
        project.join("assets/scripts/csharp/ProgressCounter.cs"),
        r#"using System.Globalization;
using Acacia.Engine;

public sealed class StepData : AcaciaDataAsset
{
    public float Step;
}

public sealed partial class ProgressCounter : AcaciaScript, IAwake, IUpdate
{
    public AssetRef<StepData> Data;
    private float StepX;
    private float Progress;
    public void Awake()
    {
        using var data = Assets.Load(Assets.Resolve<StepData>("project://assets/step.acaciadata"));
        StepX = data.Asset.Step;
    }
    public void Update()
    {
        Progress += StepX;
        Node.Name = Progress.ToString(CultureInfo.InvariantCulture);
        Debug.LogError($"ProgressCounter x={Progress}", "ProgressCounter");
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        project.join("assets/scripts/csharp/CombatSettings.cs"),
        r#"using Acacia.Engine;

[ProjectSettings("combat")]
public sealed partial class CombatSettings : AcaciaDataAsset
{
    public int MaxCombo = 1;
}

public sealed partial class CombatReader : AcaciaScript, IAwake
{
    public void Awake()
    {
        var settings = ProjectSettings.Get<CombatSettings>();
        Node.Name = $"combo={settings.MaxCombo}";
    }
}
"#,
    )
    .unwrap();
    std::fs::write(
        project.join("assets/step.acaciadata"),
        "type = \"StepData\"\nstep = 0.5\n",
    )
    .unwrap();
    std::fs::write(
        project.join("assets/worlds/main.acacia"),
        format!(
            r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "ScriptedPlay"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000a1"
name = "Mover"
dimension = "general"
order = 0

[node.scripts.ProgressCounter]
"#
        ),
    )
    .unwrap();

    // Build the project's C#.
    let mut session = EditorSession::new();
    session.replace_project(&project).expect("open the project");
    let built = session.build_scripts();
    if !built.is_success() {
        let _ = std::fs::remove_dir_all(&project);
        skip_or_fail(format!("dotnet build unavailable: {built:?}"));
        return;
    }
    let (imported, step_data) = session.import_assets(&["assets/step.acaciadata".to_string()], false);
    assert_eq!(
        imported.status,
        acacia_editor::session::EditorCommandStatus::Succeeded,
        "import Play data: {imported:?}"
    );

    // Drive the real play backend on the live authoring world.
    let mut world = session.to_node_file().unwrap();
    world.nodes[0].scripts.insert(
        "ProgressCounter".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from([(
            "Data".to_string(),
            acacia_binary::Value::String(step_data.unwrap()[0].to_string()),
        )])),
    );
    let mut backend = RuntimePlayBackend::new(&[]);
    let lines = LogLines::default();
    let enter = acacia_tracing_test_support::with_subscriber(lines.clone(), || {
        backend.enter(PlaySessionStart::new(&world, &project))
    })
    .unwrap();
    // The scripts load before the world, so the load knows the script the node
    // names and the data asset type the script refers to.
    let lines = lines.0.lock().unwrap().clone();
    assert!(!lines.is_empty(), "entering Play logs through the subscriber");
    for unknown in ["no selected script host owns", "no loader registered"] {
        assert!(!lines.iter().any(|line| line.contains(unknown)), "{lines:#?}");
    }
    assert!(
        enter.logs.iter().any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load: {:?}",
        enter.logs
    );

    let step = backend.step(10).unwrap();
    let progress_after_ten_steps = backend.snapshot().unwrap();
    assert_eq!(
        progress_after_ten_steps.nodes[0].name.as_ref(),
        "5",
        "C# Update should set core progress to exact 10*0.5=5",
    );

    // The script's Debug.LogError was captured into the console stream.
    let captured: Vec<_> = enter
        .logs
        .iter()
        .chain(step.logs.iter())
        .filter(|l| l.message.contains("ProgressCounter x="))
        .collect();
    assert!(!captured.is_empty(), "expected captured C# logs, got: {:?}", step.logs);
    assert_eq!(captured[0].level, PlayLogLevel::Error);

    backend.exit().unwrap();
    assert!(!backend.is_active());

    let second_enter = backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert!(
        second_enter
            .logs
            .iter()
            .any(|l| l.message.contains("Loaded C# scripts")),
        "scripts should load on second play: {:?}",
        second_enter.logs
    );
    let second_step = backend.step(4).unwrap();
    let second_progress = backend.snapshot().unwrap();
    assert_eq!(
        second_progress.nodes[0].name.as_ref(),
        "2",
        "second play should start from the authoring world and set core progress to exact 4*0.5=2",
    );
    assert!(
        second_enter
            .logs
            .iter()
            .chain(second_step.logs.iter())
            .any(|l| l.message.contains("ProgressCounter x=")),
        "expected captured C# logs after second play, got: {:?}",
        second_step.logs
    );

    backend.exit().unwrap();

    assert_project_owned_settings_load_before_awake_and_reload(&mut session, &project);
    let _ = std::fs::remove_dir_all(&project);
}

#[acacia_script_rs::script::data(name = "CombatSettings")]
#[acacia_script_rs::script::project_settings("combat")]
#[derive(Debug, PartialEq)]
struct SharedRustCombatSettings {
    #[field]
    max_combo: i32,
}

impl Default for SharedRustCombatSettings {
    fn default() -> Self {
        Self { max_combo: 1 }
    }
}

fn load_rust_shared_combat_settings(project: &Path) -> Result<i32, String> {
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    acacia_app::load_authored_runtime_settings_with_policy(
        &mut app.world,
        project,
        |_| true,
        acacia_app::UnownedProjectSettings::Defer,
    )
    .map_err(|report| report.summary())?;
    let claims = acacia_app::ProjectSettingsClaims {
        managed: Vec::new(),
        native: acacia_script_host::collect_linked_project_settings_claims(),
    };
    let report = acacia_app::finalize_project_settings(&mut app.world, &claims);
    if !report.is_success() {
        return Err(report.summary());
    }
    let id = acacia_core::AssetId::from_stable_name("settings://combat");
    let tables = app.world.resource::<acacia_app::ProjectSettingsTables>();
    let bytes = tables.get(id).expect("combat table staged");
    let table = acacia_binary::binary_value::decode_table(bytes).map_err(|e| e.to_string())?;
    let max_combo = table
        .get("max_combo")
        .and_then(acacia_binary::Value::as_integer)
        .ok_or_else(|| "missing max_combo".to_string())?;
    Ok(max_combo as i32)
}

fn assert_project_owned_settings_load_before_awake_and_reload(session: &mut EditorSession, project: &Path) {
    let project = project.to_path_buf();
    std::fs::create_dir_all(project.join("settings/project")).unwrap();

    let cs_path = project.join("assets/scripts/csharp/CombatSettings.cs");
    let combat_file = project.join("settings/project/combat.acaciadata");
    std::fs::write(&combat_file, "type = \"CombatSettings\"\nmax_combo = 6\n").unwrap();

    let mut scripts = acacia_binary::Table::new();
    scripts.insert(
        "CombatReader".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    let world = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: "00000000-0000-0000-0000-0000000000ab".parse().unwrap(),
            name: "ProjectSettingsPlay".to_string(),
            format_version: NODE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: "00000000-0000-0000-0000-0000000000b1".parse().unwrap(),
            name: "Reader".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts,
            refs: acacia_node::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }],
    };
    let mut backend = RuntimePlayBackend::new(&[]);

    // 1. Valid custom settings file with explicit `type` read by both C# Awake and Rust.
    let enter = backend.enter(PlaySessionStart::new(&world, &project));
    assert!(
        enter.is_ok(),
        "C#-claimed settings/project/combat.acaciadata should load before Awake, got: {:?}",
        enter.err()
    );
    assert_eq!(backend.snapshot().unwrap().nodes[0].name.as_ref(), "combo=6");
    assert_eq!(load_rust_shared_combat_settings(&project).unwrap(), 6);
    backend.exit().unwrap();

    // 2. Omitted `type` header is allowed in both C# and Rust.
    std::fs::write(&combat_file, "max_combo = 8\n").unwrap();
    backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert_eq!(backend.snapshot().unwrap().nodes[0].name.as_ref(), "combo=8");
    assert_eq!(load_rust_shared_combat_settings(&project).unwrap(), 8);
    backend.exit().unwrap();

    // 3. Wrong `type` header fails in both C# and Rust naming the file and wrong type.
    std::fs::write(&combat_file, "type = \"WrongSettings\"\nmax_combo = 8\n").unwrap();
    let cs_wrong = backend
        .enter(PlaySessionStart::new(&world, &project))
        .expect_err("wrong type header must fail C# Play")
        .to_string();
    assert!(
        cs_wrong.contains("combat.acaciadata") && cs_wrong.contains("WrongSettings"),
        "{cs_wrong}"
    );
    let rs_wrong = load_rust_shared_combat_settings(&project).expect_err("wrong type header must fail Rust");
    assert!(
        rs_wrong.contains("combat.acaciadata") && rs_wrong.contains("WrongSettings"),
        "{rs_wrong}"
    );

    // 4. Exact same file with an unknown field fails in BOTH C# and Rust naming the file and field.
    std::fs::write(
        &combat_file,
        "type = \"CombatSettings\"\nmax_combo = 6\nbogus_field = 99\n",
    )
    .unwrap();
    let cs_unknown = backend
        .enter(PlaySessionStart::new(&world, &project))
        .expect_err("unknown field must fail C# Play")
        .to_string();
    assert!(
        cs_unknown.contains("combat.acaciadata") && cs_unknown.contains("bogus_field"),
        "{cs_unknown}"
    );
    let rs_unknown = load_rust_shared_combat_settings(&project).expect_err("unknown field must fail Rust");
    assert!(
        rs_unknown.contains("combat.acaciadata") && rs_unknown.contains("bogus_field"),
        "{rs_unknown}"
    );

    // 5. Exact same malformed file fails in BOTH C# and Rust naming the file.
    std::fs::write(&combat_file, "max_combo = [broken\n").unwrap();
    let cs_malformed = backend
        .enter(PlaySessionStart::new(&world, &project))
        .expect_err("malformed file must fail C# Play")
        .to_string();
    assert!(cs_malformed.contains("combat.acaciadata"), "{cs_malformed}");
    let rs_malformed = load_rust_shared_combat_settings(&project).expect_err("malformed file must fail Rust");
    assert!(rs_malformed.contains("combat.acaciadata"), "{rs_malformed}");

    // 6. Unclaimed key fails naming file, key, and saying no engine package and no script type reads it.
    std::fs::write(&combat_file, "type = \"CombatSettings\"\nmax_combo = 6\n").unwrap();
    let typo_file = project.join("settings/project/unclaimed_typo.acaciadata");
    std::fs::write(&typo_file, "value = 1\n").unwrap();
    let unclaimed = backend
        .enter(PlaySessionStart::new(&world, &project))
        .expect_err("unclaimed settings/project/unclaimed_typo.acaciadata must fail Play")
        .to_string();
    assert!(unclaimed.contains("unclaimed_typo"), "{unclaimed}");
    assert!(unclaimed.contains("unclaimed_typo.acaciadata"), "{unclaimed}");
    assert!(
        unclaimed.contains("no engine package and no script type reads it"),
        "{unclaimed}"
    );
    std::fs::remove_file(&typo_file).unwrap();

    // 7. Reload replaces claims: removing CombatSettings drops the claim on "combat" (failing
    //    reload while combat.acaciadata is in the session), and adding LootSettings claims "loot".
    backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert_eq!(backend.snapshot().unwrap().nodes[0].name.as_ref(), "combo=6");
    std::fs::write(
        &cs_path,
        r#"using Acacia.Engine;

[ProjectSettings("loot")]
public sealed partial class LootSettings : AcaciaDataAsset
{
    public int GoldBonus = 1;
}

public sealed partial class CombatReader : AcaciaScript, IAwake
{
    public void Awake()
    {
        var loot = ProjectSettings.Get<LootSettings>();
        Node.Name = $"gold={loot.GoldBonus}";
    }
}
"#,
    )
    .unwrap();
    assert!(session.build_scripts().is_success(), "rebuild V2 scripts for reload");
    let reload_err = backend
        .reload_scripts(&project)
        .expect_err("removing CombatSettings must leave combat.acaciadata unclaimed on reload")
        .to_string();
    assert!(
        reload_err.contains("combat") && reload_err.contains("combat.acaciadata"),
        "{reload_err}"
    );
    if backend.is_active() {
        backend.exit().unwrap();
    }

    // With combat.acaciadata replaced by loot.acaciadata, the newly claimed LootSettings loads
    // before Awake and survives a live script reload cleanly.
    std::fs::remove_file(&combat_file).unwrap();
    let loot_file = project.join("settings/project/loot.acaciadata");
    std::fs::write(&loot_file, "type = \"LootSettings\"\ngold_bonus = 4\n").unwrap();
    backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert_eq!(backend.snapshot().unwrap().nodes[0].name.as_ref(), "gold=4");
    backend
        .reload_scripts(&project)
        .expect("live reload with claimed loot.acaciadata should re-finalize cleanly");
    assert_eq!(backend.snapshot().unwrap().nodes[0].name.as_ref(), "gold=4");
    backend.exit().unwrap();
}
