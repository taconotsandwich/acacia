use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_app::MinimalPlugins;
use acacia_core::AssetState;
use acacia_core::{Asset, AssetId};
use acacia_ecs::{Component, WorldAccess};
use acacia_loader::catalog::TomlCatalog;
use acacia_loader::{AssetServer, Text, TextLoader};
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::ctx::ScriptSeams;
use acacia_script_rs::script::{AssetHandle, Assets, ScriptCtx, Start, Update, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

const KEY: &str = "project://assets/server-message.txt";

#[script]
#[derive(Clone, Default)]
struct AssetReader {
    handle: Option<AssetHandle<Text>>,
    content: String,
}

impl Start for AssetReader {
    fn start(&mut self, cx: &mut ScriptCtx<'_>) {
        let asset_ref = Assets::resolve::<Text>(cx, KEY).expect("host asset key");
        self.handle = Some(Assets::load(cx, asset_ref).expect("host asset loader"));
    }
}

impl Update for AssetReader {
    fn update(&mut self, _cx: &mut ScriptCtx<'_>) {
        if let Some(handle) = self.handle.as_ref().filter(|handle| handle.is_loaded()) {
            self.content = handle.text().expect("loaded text payload");
        }
    }
}

#[test]
fn native_host_loads_assets_through_its_installed_seam() {
    let mut app = fixture_app();
    app.add_plugins(MinimalPlugins);
    let id = AssetId::new();
    let catalog = TomlCatalog::from_toml(&format!(
        r#"schema = {FIXTURE_CATALOG_SCHEMA}
[[groups]]
id = 1
file = "resident.bin"
compression = "none"
[[entries]]
asset_id = "{id}"
type_name = "{}"
content_group = 1
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["{KEY}"]
"#,
        Text::TYPE_NAME
    ))
    .unwrap();
    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.add_catalog(catalog);
    let resident = server.load_from_bytes::<Text>(id, b"server asset payload");
    assert_eq!(resident.state(), AssetState::Loaded);
    app.world.insert_resource(server);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, AssetReader::name(), &[]);
    run_native_boot_attach(&mut app).unwrap();
    app.run_once();

    let seams = ScriptSeams::default();
    let cx =
        acacia_script_host::engine::new_script_ctx(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&app.world), &seams);
    assert_eq!(cx.get::<AssetReader>().unwrap().content, "server asset payload");
    drop(cx);
    assert!(app.world.despawn(entity));
}
