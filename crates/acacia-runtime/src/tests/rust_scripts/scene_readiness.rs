use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_app::MinimalPlugins;
use acacia_core::{Asset, AssetId, AssetRef};
use acacia_ecs::WorldAccess;
use acacia_loader::{AssetLoaderPlugin, AssetServer, MemoryProvider, Text, TextLoader, catalog::TomlCatalog};
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_rs::script::{Awake, ScriptCtx, Start, Update, script};

#[script]
#[derive(Clone, Default)]
struct SceneAssetProbe {
    #[field(formerly_named("old_text"))]
    text: AssetRef<Text>,
    observations: Vec<(&'static str, bool)>,
}

impl SceneAssetProbe {
    fn observe(&mut self, cx: &ScriptCtx<'_>, phase: &'static str) {
        let ready = cx
            .load_asset_by_id::<Text>(self.text.id())
            .is_ok_and(|handle| handle.is_loaded());
        self.observations.push((phase, ready));
    }
}

impl Awake for SceneAssetProbe {
    fn awake(&mut self, cx: &mut ScriptCtx<'_>) {
        self.observe(cx, "Awake");
    }
}

impl Start for SceneAssetProbe {
    fn start(&mut self, cx: &mut ScriptCtx<'_>) {
        self.observe(cx, "Start");
    }
}

impl Update for SceneAssetProbe {
    fn update(&mut self, cx: &mut ScriptCtx<'_>) {
        self.observe(cx, "Update");
    }
}

#[test]
fn scene_script_assets_are_ready_before_awake_start_and_the_first_update() {
    assert_eq!(
        observe_scene_asset("text"),
        [("Awake", true), ("Start", true), ("Update", true)]
    );
}

#[test]
fn scene_script_assets_stored_under_a_former_key_are_ready_before_awake() {
    assert_eq!(
        observe_scene_asset("old_text"),
        [("Awake", true), ("Start", true), ("Update", true)]
    );
}

/// Load a scene whose probe stores its asset under `key`, run one frame, and
/// return whether the asset was ready at each lifecycle step.
fn observe_scene_asset(key: &str) -> Vec<(&'static str, bool)> {
    let mut app = super::fixture_app();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(AssetLoaderPlugin);
    super::wire_native_rust_scripts(&mut app).unwrap();
    let asset = AssetId::new();
    let catalog = TomlCatalog::from_toml(&format!(
        r#"schema = {FIXTURE_CATALOG_SCHEMA}
[[groups]]
id = 1
file = "resident.bin"
compression = "none"
[[entries]]
asset_id = "{asset}"
type_name = "{}"
content_group = 1
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["project://assets/scene-text.txt"]
"#,
        Text::TYPE_NAME
    ))
    .unwrap();
    let mut provider = MemoryProvider::new();
    provider.insert(asset, b"ready for Awake".to_vec());
    let server = app.world.resource_mut::<AssetServer>();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);
    let node = uuid::Uuid::new_v4();
    let source = format!(
        r#"[node_file]
id = "{}"
name = "Ready lifecycle"
format_version = {NODE_FORMAT}
[[node]]
id = "{node}"
name = "Probe"
dimension = "general"
[node.scripts."acacia_runtime::SceneAssetProbe"]
{key} = "{asset}"
"#,
        uuid::Uuid::new_v4()
    );
    let scene = acacia_node::parse_node_file(&source).unwrap();
    acacia_node::load_node_file_into_world(&mut app.world, &scene).unwrap();
    super::run_native_boot_attach(&mut app).unwrap();
    app.run_once();
    let entity = app.world.lookup_by_id(node).unwrap();
    let seams = ScriptSeams::default();
    let cx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&app.world), &seams);
    let observed = cx.get::<SceneAssetProbe>().unwrap().observations.clone();
    drop(cx);
    app.shutdown().unwrap();
    observed
}
