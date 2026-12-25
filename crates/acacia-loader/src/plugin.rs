use acacia_app::{FrameDemand, Plugin};
use acacia_ecs::{Command, Commands, Phase, Res, ResMut, Resource, World};

use crate::eviction::{AssetMemoryConfig, MemoryPressureEvent};
use crate::loader::{BytesLoader, FloatCurveLoader, TextLoader};
use crate::server::{AssetEvent, AssetServer};

/// Core asset loading plugin. Inserts the `AssetServer` resource and
/// registers the `AssetEvent` event type.
pub struct AssetLoaderPlugin;

struct RefCountCleanupTick {
    frame: u8,
    cadence: u8,
    last_pressure: Option<MemoryPressureEvent>,
}

impl Resource for RefCountCleanupTick {}

impl Default for RefCountCleanupTick {
    fn default() -> Self {
        Self {
            frame: 0,
            cadence: 30,
            last_pressure: None,
        }
    }
}

impl Plugin for AssetLoaderPlugin {
    fn build(&self, app: &mut acacia_app::App) {
        #[cfg(feature = "std")]
        acacia_inspection::register_provider(
            &mut app.world,
            acacia_inspection::InspectionProviderFactory(crate::inspection::loader_inspection_provider),
        );
        let frame_demand = app.world.resource::<FrameDemand>().clone();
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
            let mut server = app.world.resource_mut::<AssetServer>();
            server.connect_frame_demand(frame_demand);
            server.register_loader(BytesLoader);
            server.register_loader(TextLoader);
            server.register_loader(FloatCurveLoader);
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
    tick.frame = tick.frame.saturating_add(1);
    if tick.frame < tick.cadence.max(1) {
        return;
    }
    tick.frame = 0;
    let pressure = server.enforce_memory_budget(&config);
    if pressure != tick.last_pressure {
        if let Some(event) = pressure.clone() {
            commands.add(SendMemoryPressureCommand { event });
        }
        tick.last_pressure = pressure;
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
#[path = "tests/plugin/mod.rs"]
mod tests;
