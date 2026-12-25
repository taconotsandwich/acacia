use super::*;
use acacia_app::{App, FrameDemand, FrameRenderMode, FrameUpdateMode, FrameWork};
use acacia_asset::encode_asset_group;
use acacia_core::{Asset, AssetId, PackCompression, Resource};

use crate::binary_catalog::{BinaryCatalog, generate_catalog};
use crate::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use crate::error::AssetError;
use crate::loader::{AssetLoader, LoadContext, Text as RuntimeTextAsset};
use crate::provider::PackedMemoryProvider;
use acacia_core::AssetState;

struct TextAsset {
    content: String,
}
impl Resource for TextAsset {}
impl Asset for TextAsset {
    const TYPE_NAME: &'static str = "TextAsset";
}

struct TextLoader;
impl AssetLoader for TextLoader {
    type Asset = TextAsset;
    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TextAsset, AssetError> {
        let content = String::from_utf8(bytes.to_vec()).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        Ok(TextAsset { content })
    }
    fn extensions(&self) -> &[&str] {
        &["txt"]
    }
}

#[test]
fn plugin_inserts_asset_server() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    assert!(app.world.get_resource::<AssetServer>().is_some());
}

#[test]
fn plugin_connects_asset_completion_to_frame_demand() {
    let mut app = App::new();
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    app.add_resource(demand.clone());
    app.add_plugin(AssetLoaderPlugin);
    let _ = demand.take_work();

    app.world
        .resource::<AssetServer>()
        .load_from_bytes::<RuntimeTextAsset>(AssetId::new(), b"frame demand");

    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
}

#[test]
fn plugin_inserts_memory_config() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    assert!(app.world.get_resource::<AssetMemoryConfig>().is_some());
}

#[test]
fn plugin_registers_asset_event() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    let events = app.world.read_events::<AssetEvent>();
    assert!(events.is_some());
}

#[test]
fn plugin_registers_memory_pressure_event() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    let events = app.world.read_events::<MemoryPressureEvent>();
    assert!(events.is_some());
}

#[test]
fn player_plugin_registers_binary_loader() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);

    let handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::loader::Bytes>(AssetId::new(), b"packed bytes");

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().bytes(), b"packed bytes");
}

#[test]
fn player_plugin_registers_the_float_curve_loader() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    let server = app.world.resource::<AssetServer>();
    assert!(
        server
            .loader_type_names()
            .any(|name| name == acacia_curve::FloatCurve::TYPE_NAME)
    );

    let document: acacia_binary::Value = toml::from_str(
        "type = \"acacia.curve.floatcurve\"\nschema = 0\ncurve = { keys = [{ time = 0.0, value = 2.0 }] }\n",
    )
    .unwrap();
    let bytes = acacia_binary::binary_value::encode(&document).unwrap();
    let handle = server.load_from_bytes::<acacia_curve::FloatCurve>(AssetId::new(), &bytes);

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().curve().sample(5.0), 2.0);
}

#[test]
fn player_plugin_decodes_text_from_a_packed_group() {
    let asset_id = AssetId::new();
    let payload = b"packed text";
    let encoded =
        encode_asset_group(PackCompression::None, &[(asset_id, payload.as_slice())]).expect("encode packed group");
    let record = &encoded.records()[0];
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "content.bin".to_string(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id,
        type_name: "acacia.loader.text".to_string(),
        content_group: group.id,
        offset: record.offset,
        compressed_size: record.compressed_size,
        uncompressed_size: payload.len() as u32,
        dependencies: Vec::new(),
        keys: vec!["project://assets/story.txt".to_string()],
        labels: Vec::new(),
    };
    let catalog = BinaryCatalog::from_bytes(
        &generate_catalog(core::slice::from_ref(&entry), core::slice::from_ref(&group)).unwrap(),
    )
    .expect("decode binary catalog");
    let mut provider = PackedMemoryProvider::new();
    provider.insert_group(&group.file, encoded.into_bytes());

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    let mut server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);

    let bytes = server.fetch_raw_bytes(asset_id).expect("fetch packed text");
    let handle = server.load_from_bytes::<RuntimeTextAsset>(asset_id, &bytes);

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().text(), "packed text");
}

#[test]
fn integration_plugin_load_and_tick() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);

    {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(TextLoader);
    }

    let id = AssetId::new();
    let handle = {
        let server = app.world.resource::<AssetServer>();
        server.load_from_bytes::<TextAsset>(id, b"integrated")
    };

    assert_eq!(handle.state(), AssetState::Loaded);
    assert_eq!(handle.get().unwrap().content, "integrated");

    // First update: tick system drains events via command, commands are flushed
    app.update();
    // Second update: swaps event buffers so we can read from front
    app.update();

    let events = app.world.read_events::<AssetEvent>().unwrap();
    assert_eq!(events.len(), 1);
    assert!(matches!(&events[0], AssetEvent::Loaded { id: eid, .. } if *eid == id));
}

#[test]
fn repeated_pressure_is_coalesced_and_recovery_rearms_reporting() {
    fn count(app: &mut App) -> usize {
        (0..4)
            .map(|_| {
                app.update();
                app.world.read_events::<MemoryPressureEvent>().unwrap().len()
            })
            .sum()
    }
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.world.resource_mut::<RefCountCleanupTick>().cadence = 1;
    *app.world.resource_mut::<AssetMemoryConfig>() = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 0,
    };
    let handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::Bytes>(AssetId::new(), &vec![0; 2 * 1024 * 1024]);
    assert_eq!(count(&mut app), 1);
    assert_eq!(count(&mut app), 0);
    drop(handle);
    assert_eq!(count(&mut app), 0);
    assert_eq!(app.world.resource::<AssetServer>().resident_memory().total_bytes(), 0);
    let _handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::Bytes>(AssetId::new(), &vec![0; 2 * 1024 * 1024]);
    assert_eq!(count(&mut app), 1);
}
