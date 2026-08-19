use acacia_app::Plugin;
use acacia_ecs::{Command, Commands, Phase, Res, ResMut, Resource, World};

use crate::eviction::{AssetMemoryConfig, MemoryPressureEvent};
use crate::loader::{BinaryAssetLoader, TextAssetLoader};
use crate::server::{AssetEvent, AssetServer};

/// Core asset loading plugin. Inserts the `AssetServer` resource and
/// registers the `AssetEvent` event type.
pub struct AssetLoaderPlugin;

struct RefCountCleanupTick {
    frame: u8,
    cadence: u8,
}

impl Resource for RefCountCleanupTick {}

impl Default for RefCountCleanupTick {
    fn default() -> Self {
        Self {
            frame: 0,
            cadence: 30,
        }
    }
}

impl Plugin for AssetLoaderPlugin {
    fn build(&self, app: &mut acacia_app::App) {
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        if app.world.get_resource::<AssetMemoryConfig>().is_none() {
            app.add_resource(AssetMemoryConfig::default());
        }
        if app.world.get_resource::<RefCountCleanupTick>().is_none() {
            app.add_resource(RefCountCleanupTick::default());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(BinaryAssetLoader);
            server.register_loader(TextAssetLoader);
        }
        app.add_event::<AssetEvent>();
        app.add_event::<MemoryPressureEvent>();
        app.add_system(Phase::EarlyUpdate, asset_tick_system);
        app.add_system(Phase::EarlyUpdate, ref_count_cleanup_system);
    }
}

/// System that processes pending dependency loads and drains completed
/// load events from the `AssetServer`, forwarding them to the ECS event
/// queue via commands.
fn asset_tick_system(server: Res<AssetServer>, mut commands: Commands) {
    server.process_dependencies();
    let events = server.drain_events();
    if !events.is_empty() {
        commands.add(SendAssetEventsCommand { events });
    }
}

/// System that scans handle ref counts, updates the eviction pool, and
/// evicts unreferenced assets that exceed the memory budget.
fn ref_count_cleanup_system(
    server: Res<AssetServer>,
    config: Res<AssetMemoryConfig>,
    mut tick: ResMut<RefCountCleanupTick>,
    mut commands: Commands,
) {
    tick.frame = tick.frame.wrapping_add(1);
    if !tick.frame.is_multiple_of(tick.cadence.max(1)) {
        return;
    }

    server.update_eviction_pool();

    let budget_bytes = config.unreferenced_pool_mb as u64 * 1024 * 1024;
    let evicted = server.run_eviction(budget_bytes);

    // If a hard budget is configured and we're still over, emit pressure event.
    if config.budget_mb > 0 && !evicted.is_empty() {
        let pool_bytes = server.eviction_pool_bytes();
        let total_budget = config.budget_mb as u64 * 1024 * 1024;
        if pool_bytes > total_budget {
            commands.add(SendMemoryPressureCommand {
                event: MemoryPressureEvent {
                    current_usage_bytes: pool_bytes,
                    budget_bytes: total_budget,
                    overshoot_bytes: pool_bytes - total_budget,
                },
            });
        }
    }
}

struct SendAssetEventsCommand {
    events: Vec<AssetEvent>,
}

impl Command for SendAssetEventsCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        for event in self.events {
            world.send_event(event);
        }
    }
}

struct SendMemoryPressureCommand {
    event: MemoryPressureEvent,
}

impl Command for SendMemoryPressureCommand {
    fn apply(self: Box<Self>, world: &mut World) {
        world.send_event(self.event);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::App;
    use acacia_asset::{encode_asset_group_v1, AssetGroupCompressionV1};
    use acacia_core::{Asset, AssetId, Resource};

    use crate::binary_catalog::{generate_catalog, BinaryCatalog};
    use crate::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
    use crate::error::AssetError;
    use crate::handle::HandleState;
    use crate::loader::{AssetLoader, LoadContext, TextAsset as RuntimeTextAsset};
    use crate::provider::PackedMemoryProvider;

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
            let content = String::from_utf8(bytes.to_vec())
                .map_err(|e| AssetError::Deserialize(e.to_string()))?;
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
            .load_from_bytes::<crate::loader::BinaryAsset>(AssetId::new(), b"packed bytes");

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().bytes, b"packed bytes");
    }

    #[test]
    fn player_plugin_decodes_text_from_a_packed_group() {
        let asset_id = AssetId::new();
        let payload = b"packed text";
        let encoded = encode_asset_group_v1(
            AssetGroupCompressionV1::None,
            &[(asset_id, payload.as_slice())],
        )
        .expect("encode packed group");
        let record = &encoded.records()[0];
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "content.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        };
        let entry = CatalogEntry {
            asset_id,
            type_name: "TextAsset".to_string(),
            content_group: group.id,
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size: payload.len() as u32,
            dependencies: Vec::new(),
            keys: vec!["project://assets/story.txt".to_string()],
            labels: Vec::new(),
        };
        let catalog = BinaryCatalog::from_bytes(&generate_catalog(
            std::slice::from_ref(&entry),
            std::slice::from_ref(&group),
        ))
        .expect("decode binary catalog");
        let mut provider = PackedMemoryProvider::new();
        provider.insert_group(&group.file, encoded.into_bytes());

        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        let server = app.world.resource_mut::<AssetServer>();
        server.add_catalog(catalog);
        server.add_provider(provider);

        let bytes = server.fetch_raw_bytes(asset_id).expect("fetch packed text");
        let handle = server.load_from_bytes::<RuntimeTextAsset>(asset_id, &bytes);

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().text, "packed text");
    }

    #[test]
    fn integration_plugin_load_and_tick() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);

        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TextLoader);
        }

        let id = AssetId::new();
        let handle = {
            let server = app.world.resource::<AssetServer>();
            server.load_from_bytes::<TextAsset>(id, b"integrated")
        };

        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().content, "integrated");

        // First update: tick system drains events via command, commands are flushed
        app.update();
        // Second update: swaps event buffers so we can read from front
        app.update();

        let events = app.world.read_events::<AssetEvent>().unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], AssetEvent::Loaded { id: eid, .. } if *eid == id));
    }
}
