use acacia_app::{FrameDemand, PlayerConfig, Plugin};
use acacia_ecs::{Command, Commands, Phase, Res, ResMut, Resource, World};

use crate::eviction::{AssetMemoryConfig, MemoryPressureEvent};
use crate::loader::{BytesLoader, TextLoader};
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
        let frame_demand = app
            .world
            .get_resource::<FrameDemand>()
            .map(|demand| demand.clone())
            .unwrap_or_else(|| {
                let config = app
                    .world
                    .get_resource::<PlayerConfig>()
                    .map(|config| config.clone())
                    .unwrap_or_default();
                let demand = FrameDemand::new(config.frame_update_mode, config.frame_render_mode);
                app.add_resource(demand.clone());
                demand
            });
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
            server.set_frame_demand(frame_demand);
            server.register_loader(BytesLoader);
            server.register_loader(TextLoader);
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
#[path = "tests/plugin/mod.rs"]
mod tests;
