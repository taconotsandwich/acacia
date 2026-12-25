//! Instruction counts for a rebuilt script module replacing the loaded one
//! under a running game. The prepare step builds the modules, so no count
//! includes a compiler, and a reload reads its module from disk without
//! comparing it with the loaded one, so one build stands for both.
//!
//! The C# cases count the swap itself, the state the live scripts carry over
//! and their rebinding to the assembly that takes over, hosted by CoreCLR as the
//! editor's Play hosts a project's. Rust scripts are linked into the player and
//! are replaced with it, so the Rust case counts what a running player can
//! swap: the library of a native plugin.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_app::{App, DefaultPlugins, app::DylibRegistry};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_loader::RendererManifest;
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, load_registered_node_file};
use acacia_runtime::{PlayerComposition, PlayerGraphics, PlayerOutput};
use acacia_script_fields::DynamicFieldValue;
use acacia_scripting_core::{ManagedScriptStore, ScriptTypeId};
use criterion::Criterion;
use uuid::Uuid;

#[path = "../../acacia-render-integration/benches/support/counted.rs"]
mod counted;
#[path = "support/script_modules.rs"]
mod script_modules;

use counted::{count, frame};
use script_modules::PLUGIN;

/// The scripts of a node: one with a number and a text, one with an array, a
/// list, a dictionary and a set.
const SCRIPTS: [&str; 2] = [
    "ScriptTestAssembly.AwakeFieldReader",
    "ScriptTestAssembly.MathCollectionScript",
];

/// What a script instance holds: its fixed-size fields and its collections.
#[derive(PartialEq)]
struct State {
    entity: Entity,
    script: ScriptTypeId,
    fixed: Vec<u8>,
    collections: BTreeMap<String, DynamicFieldValue>,
}

/// A game in Play with its C# scripts live. It has reloaded them once, which
/// compiles the engine's own C# for a reload, as each process does only once.
struct Play {
    app: App,
    before: Vec<State>,
}

impl Play {
    fn start(module: &Path, scripts: usize) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        let player = PlayerComposition::new(Vec::new(), RendererManifest::default(), PlayerOutput::Headless);
        player
            .add_plugins(&mut app, PlayerGraphics::Open)
            .expect("the player's plugins");
        acacia_runtime::configure_fixed_timestep(&mut app, &[]).expect("the fixed step");
        acacia_runtime::retain_managed_pinvoke_exports();
        acacia_runtime::install_pending_script_attach_pass(&mut app);
        let fields = acacia_script_fields::field_map::load_named_field_map(module).expect("the field map");
        app.world.insert_resource(fields);
        let loaded = acacia_runtime::load_managed_play(&mut app, module, &[]).expect("the module loads");
        assert!(loaded, "the directory holds the scripts");
        load_registered_node_file(&mut app.world, "", &world(scripts)).expect("the world loads");
        acacia_runtime::attach_managed_play(&mut app).expect("the scripts attach");
        frame(&mut app);
        acacia_runtime::reload_managed_play(&mut app).expect("the module reloads");
        frame(&mut app);

        let before = state(&app);
        assert_eq!(before.len(), scripts);
        Self { app, before }
    }
}

/// A world whose nodes carry `scripts` scripts between them, under a root that
/// has none.
fn world(scripts: usize) -> NodeFile {
    let nodes = scripts / SCRIPTS.len();
    let root = NodeData::general(Uuid::from_u128(2), "Root".to_owned());
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "Scripts".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: std::iter::once(root.clone())
            .chain((0..nodes).map(|index| {
                let mut node = NodeData::general(Uuid::from_u128(3 + index as u128), format!("Node {index}"));
                node.parent = Some(root.id);
                node.order = index as i32;
                let mut speed = Table::new();
                speed.insert("Speed".to_owned(), Value::Float(index as f64));
                for (script, fields) in SCRIPTS.into_iter().zip([speed, Table::new()]) {
                    node.scripts.insert(script.to_owned(), Value::Table(fields));
                }
                node
            }))
            .collect(),
    }
}

/// The state of every live script, in one order.
fn state(app: &App) -> Vec<State> {
    let store = app.world.resource::<ManagedScriptStore>();
    let mut state: Vec<_> = store
        .iter()
        .map(|(entity, script, entry)| State {
            entity,
            script,
            fixed: entry.fixed_fields().to_vec(),
            collections: store
                .dynamic_fields(entity)
                .into_iter()
                .flat_map(|fields| fields.iter_script(script.value()))
                .map(|(name, value)| (name.to_owned(), value.clone()))
                .collect(),
        })
        .collect();
    state.sort_by_key(|state| (state.entity, state.script.value()));
    state
}

/// The file the live image of the plugin was mapped from.
fn loaded_image(app: &App) -> PathBuf {
    let registry = app.world.resource::<DylibRegistry>();
    let library = registry.library(PLUGIN).expect("the plugin is live");
    library.loaded_image_path().to_path_buf()
}

fn suite(c: &mut Criterion<Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let fixture = std::env::var_os("ACACIA_BENCH_FIXTURE").expect("the script modules must be prepared");
    let fixture = PathBuf::from(fixture);
    let managed = script_modules::managed(&fixture);
    let mut group = c.benchmark_group("script_reload");
    criterion_parameterized_cases!(
        group,
        [
            ("script-reload.csharp.no-scripts", 0),
            ("script-reload.csharp.100-scripts", 100),
            ("script-reload.csharp.1000-scripts", 1_000),
        ],
        |b, &scripts| count(
            b,
            || Play::start(&managed, scripts),
            |play| acacia_runtime::reload_managed_play(&mut play.app).expect("the changed module loads"),
            |play, report| {
                assert_eq!(report.detached_scripts, play.before.len());
                assert_eq!(report.reattached_scripts, play.before.len());
                assert!(state(&play.app) == play.before, "the scripts keep their fields");
            }
        )
    );
    criterion_case!(group, "script-reload.rust.plugin-library", |b| {
        let library = script_modules::plugin(&fixture);
        count(
            b,
            || {
                let mut app = App::new();
                let name = app.load_dylib_plugin(PLUGIN, &library).expect("the plugin loads");
                assert_eq!(name, PLUGIN);
                let loaded = loaded_image(&app);
                (app, loaded)
            },
            |(app, _)| {
                app.reload_native_plugin(PLUGIN, &library)
                    .expect("the rebuilt plugin loads")
            },
            |(app, before), ()| assert_ne!(loaded_image(app), *before),
        );
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, root, destination] = args.as_slice()
        && action == "prepare"
    {
        script_modules::prepare(Path::new(root), Path::new(destination));
        return;
    }
    counted::use_one_worker();
    benches();
}
