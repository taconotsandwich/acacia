//! ECS plugin for interest management.
//!
//! # System placement
//!
//! The relevancy update runs in `LateUpdate` inside the `"net_interest"` set.
//! Script replication orders that set before `"net_replication_emit"`, so what
//! a frame sends follows the relevancy sets of that frame:
//!
//! ```text
//! LateUpdate:  net_interest  →  net_replication_emit  →  net_flush
//! ```
//!
//! # Usage
//!
//! ```rust,ignore
//! let tracker = InterestTracker::new(InterestConfig::new(200.0));
//! app.add_plugin(InterestPlugin::new(tracker));
//! ```

use std::sync::Mutex;

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::core::net::ConnectionId;
use crate::core::net::NetEvent;
use crate::interest::tracker::InterestTracker;

/// Plugin that registers `InterestTracker` as a resource and installs the
/// `net_interest` system in `LateUpdate`.
///
/// The update is an exclusive system that uses the three-phase tracker API
/// (`plan_update` -> `resolve_custom` -> `apply_update`), so the
/// `&mut InterestTracker` borrow and the `&World` borrow that
/// `NetworkVisibility::Custom` predicates need never overlap.
pub struct InterestPlugin {
    tracker: Mutex<Option<InterestTracker>>,
}

impl InterestPlugin {
    /// Construct with a pre-configured [`InterestTracker`].
    pub fn new(tracker: InterestTracker) -> Self {
        Self {
            tracker: Mutex::new(Some(tracker)),
        }
    }
}

impl Plugin for InterestPlugin {
    fn build(&self, app: &mut App) {
        // Take ownership of the tracker when the plugin builds.
        let tracker = self
            .tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .expect("InterestPlugin::build called twice");

        app.add_resource(tracker);

        app.add_exclusive_system_to_set(Phase::LateUpdate, "net_interest", net_interest_update);

        // Disconnect handler: clean up per-connection state (relevancy sets
        // + view origins) for any client that has disconnected since the
        // last frame. Without this, `client_sets[conn]` would leak entries
        // for the lifetime of the process.
        app.add_exclusive_system_to_set(Phase::EarlyUpdate, "net_interest", net_interest_handle_disconnect);

        // Register the net_interest marker in LateUpdate so set ordering
        // APIs can reference it by name.
        app.schedule
            .add_system_to_set(Phase::LateUpdate, "net_interest", net_interest_marker);

        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", "net_interest");
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Marker system installed in `"net_interest"` for set-ordering APIs.
fn net_interest_marker(_: acacia_ecs::ResMut<InterestTracker>) {}

/// The `net_interest` system: drives [`InterestTracker`]'s three-phase
/// update each tick.
///
/// The tracker lives inside `World::resources`, so a `&World` taken while a
/// `&mut InterestTracker` is live would alias it. The tick is therefore split
/// into three phases, each of which holds at most one of the two borrows:
///
/// 1. `plan_update`: take `&InterestTracker` from `&world`, compute candidate
///    sets and clone the `Arc<dyn Fn>` of every `Custom` predicate that still
///    needs a `&World` to decide. The plan is owned, so the borrow ends at the
///    call boundary.
/// 2. `InterestUpdatePlan::resolve_custom(&world)`: evaluate each `Custom`
///    predicate; no tracker borrow is live.
/// 3. `apply_update`: take `&mut InterestTracker` from `&mut world` and store
///    the resolved relevancy sets.
pub fn net_interest_update(world: &mut acacia_ecs::World) {
    if world.get_resource::<InterestTracker>().is_none() {
        return;
    }

    let entities = world.resource::<InterestTracker>().tracked_entities();
    let ownership: Vec<_> = entities
        .into_iter()
        .map(|entity| {
            (
                entity,
                world.is_alive(entity),
                world
                    .get_component::<crate::authority::NetworkOwner>(entity)
                    .map(|owner| owner.0),
            )
        })
        .collect();
    let session = world
        .get_resource::<crate::replication::ReplicationBridgeSession>()
        .filter(|bridge| bridge.status().generation != 0)
        .map(|bridge| (bridge.status().generation, bridge.peers()));
    {
        let mut tracker = world.resource_mut::<InterestTracker>();
        tracker.synchronize_entities(ownership);
        if let Some((generation, peers)) = session {
            tracker.synchronize_peers(generation, &peers);
        }
    }

    // Phase 1: read-only inspection of the tracker. The `&world` borrow
    // taken by `world.resource::<InterestTracker>()` ends with this
    // statement because `plan_update` returns owned data (no lifetime
    // tied to `&self`).
    let plan = world.resource::<InterestTracker>().plan_update();

    // Phase 2: resolve `Custom` predicates against `&world`. No tracker
    // borrow is held here.
    let resolved = plan.resolve_custom(world);

    // Phase 3: commit. The earlier `&world` shared borrow is dead by
    // this point (Rust's borrow checker enforces it), so taking
    // `&mut world.resource(InterestTracker)` is sound.
    world.resource_mut::<InterestTracker>().apply_update(resolved);
}

/// Drain `NetEvent` and call `InterestTracker::remove_client` for every
/// disconnect since the last frame. Installed in `EarlyUpdate`.
///
/// The events arrive via the double-buffered ECS event queue (registered by
/// [`NetPlugin`]) so visibility is `(send_event) -> swap -> (read)`; running
/// this in `EarlyUpdate` after the schedule's per-frame swap means we see
/// disconnects from the previous frame onward, which is the correct
/// "next-tick cleanup" semantic.
pub fn net_interest_handle_disconnect(world: &mut acacia_ecs::World) {
    // Snapshot the disconnected conn ids without holding a borrow that
    // overlaps with the tracker's mutable access below.
    let to_remove: Vec<ConnectionId> = match world.read_events::<NetEvent>() {
        Some(events) => events
            .iter()
            .filter_map(|ev| match ev {
                NetEvent::Disconnected { conn, .. } => Some(*conn),
                _ => None,
            })
            .collect(),
        None => Vec::new(),
    };
    if to_remove.is_empty() {
        return;
    }
    if let Some(mut tracker) = world.get_resource_mut::<InterestTracker>() {
        for conn in to_remove {
            tracker.remove_client(conn);
        }
    }
}
