//! ECS plugin for interest management.
//!
//! # System placement
//!
//! Per spec §W3-deviations, the spatial-grid update system lives in
//! `LateUpdate` inside the `"net_interest"` set, which runs **before**
//! `"net_sync"` so the replication module sees an up-to-date relevancy set
//! during its own LateUpdate systems.
//!
//! ```text
//! LateUpdate:  net_interest  →  net_sync  →  net_flush
//! ```
//!
//! Per spec compliance: the set is named `"net_interest"` (matching the
//! other modules' shorthand). The spec previously called it
//! `"net_interest_update"`; the module function is named that for symmetry,
//! but external set-ordering callers should use `"net_interest"`.
//!
//! # Schedule ordering
//!
//! TODO(acacia-ecs): when exclusive systems honor set ordering (see
//! `acacia-ecs/src/schedule/executor.rs:178-193, 285-287, 300-313`),
//! plugin-add-order will stop being load-bearing. Until then, prefer the
//! [`acacia_net::AllPlugins`] group which inserts modules in the canonical
//! order (Authority → Interest → Replication → Core).
//!
//! # Usage
//!
//! ```rust,ignore
//! let tracker = InterestTracker::new(InterestConfig::new(200.0));
//! app.add_plugin(InterestPlugin::new(tracker));
//! ```

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::core::net::ConnectionId;
use crate::core::net::NetEvent;
use crate::interest::tracker::InterestTracker;

/// Plugin that registers `InterestTracker` as a resource and installs the
/// `net_interest` system in `LateUpdate`.
///
/// The single installed system is an exclusive system: it takes
/// `&mut World` and uses the split-borrow pattern (resource-mut on the
/// tracker, shared borrow of `&World` for `Custom` predicates) so that all
/// `NetworkRelevancy` variants — including `Custom` closures that touch
/// world state — work out of the box.
pub struct InterestPlugin {
    tracker: Option<InterestTracker>,
}

impl InterestPlugin {
    /// Construct with a pre-configured [`InterestTracker`].
    pub fn new(tracker: InterestTracker) -> Self {
        Self {
            tracker: Some(tracker),
        }
    }
}

impl Plugin for InterestPlugin {
    fn build(&self, app: &mut App) {
        // This is called exactly once; we take the tracker out of the Option.
        // Plugin::build takes `&self`, so we use the same pattern as NetPlugin:
        // wrap the field in an Option behind a Mutex; here we use a raw cast
        // (consistent with the existing pattern used elsewhere). It's safe
        // because `Plugin::build` is called exactly once by `App::add_plugin`.
        let tracker = unsafe {
            let ptr =
                &self.tracker as *const Option<InterestTracker> as *mut Option<InterestTracker>;
            (*ptr).take().expect("InterestPlugin::build called twice")
        };

        app.add_resource(tracker);

        // Single exclusive system that uses split-borrow to pass &World to
        // Custom predicates. This is the same pattern net_sync_server uses
        // (see replication/systems.rs::net_sync_server).
        app.add_exclusive_system(Phase::LateUpdate, net_interest_update);

        // W9 S-H3: drain the spawn/despawn queues at the end of
        // LateUpdate. The queues otherwise grow without bound on
        // long-running servers with high entity churn. See
        // [`net_interest_drain_queues`] for the consumer-handshake.
        app.add_resource(InterestQueueConsumer::default());
        app.add_exclusive_system(Phase::LateUpdate, net_interest_drain_queues);

        // Disconnect handler: clean up per-connection state (relevancy sets
        // + view origins) for any client that has disconnected since the
        // last frame. Without this, `client_sets[conn]` would leak entries
        // for the lifetime of the process.
        app.add_exclusive_system(Phase::EarlyUpdate, net_interest_handle_disconnect);

        // Register the net_interest marker in LateUpdate so set ordering
        // APIs can reference it by name.
        app.schedule
            .add_system_to_set(Phase::LateUpdate, "net_interest", net_interest_marker);

        // Declare ordering: net_interest before net_sync.
        // TODO(acacia-ecs): once exclusive systems honor named-set ordering,
        // this becomes load-bearing. Today the canonical plugin-add order
        // (Interest before Replication) is what actually enforces it; see
        // `crate::AllPlugins`.
        app.schedule
            .configure_set_order(Phase::LateUpdate, "net_interest", "net_sync");
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Marker system installed in `"net_interest"` for set-ordering APIs.
fn net_interest_marker(_: acacia_ecs::ResMut<InterestTracker>) {}

/// The `net_interest` system: calls `InterestTracker::update` each tick.
///
/// Exclusive system. Uses the split-borrow pattern to give `Custom`
/// predicates a real `&World`. We hold `&mut World`; we take a raw pointer
/// to the `InterestTracker` resource and then reborrow the world immutably
/// for the predicate evaluation. The `InterestTracker` resource is stored
/// in `World::resources` and does not alias any archetype storage that the
/// `Custom` closures inspect, so the split is sound. This mirrors the
/// pattern `net_sync_server` uses for `Archetypes` + `ReplicationTicks`.
pub fn net_interest_update(world: &mut acacia_ecs::World) {
    if world.get_resource::<InterestTracker>().is_none() {
        return;
    }

    // SAFETY: We obtain a raw pointer to the `InterestTracker` resource
    // (which lives in `World::resources`, not in any archetype column),
    // then immediately reborrow the world immutably for the predicate
    // evaluation. The mutable access to the tracker does not overlap with
    // the immutable view of archetype data the predicates inspect. The
    // raw pointer is consumed within this function so no aliasing leaks
    // out.
    let tracker_ptr: *mut InterestTracker = {
        let t: &mut InterestTracker = world.resource_mut::<InterestTracker>();
        t as *mut InterestTracker
    };
    // `world` is no longer borrowed by `t` after the block above; we can
    // reborrow it immutably for the predicate call.
    let world_ref: &acacia_ecs::World = &*world;
    unsafe { (*tracker_ptr).update(world_ref) }
}

/// W9 S-H3: drain the spawn / despawn queues at the end of the interest
/// update phase. Per the W6 design the replication module is the
/// consumer of these queues; today replication gates entities via the
/// `client_set` snapshot on each tick (`replication/systems.rs:396-415`),
/// so the spawn/despawn queues are an additional fan-out signal that
/// nobody actually consumes.
///
/// Without this system the queues grow at the entity-transition rate
/// forever (worst case: ~entity_count entries per tick on a server
/// with high churn). Until W10 wires a real consumer, we drain into
/// `/dev/null` and log a debug-level count so the rate is visible in
/// trace logs.
///
/// If a sibling consumer registers itself (by setting the resource
/// `InterestQueueConsumer::Active`), this system becomes a no-op and
/// the consumer is responsible for draining.
pub fn net_interest_drain_queues(world: &mut acacia_ecs::World) {
    // If a sibling registers as active consumer, defer to it.
    if matches!(
        world.get_resource::<InterestQueueConsumer>(),
        Some(InterestQueueConsumer::Active),
    ) {
        return;
    }
    if let Some(tracker) = world.get_resource_mut::<InterestTracker>() {
        let spawned = tracker.drain_spawns();
        let despawned = tracker.drain_despawns();
        if !spawned.is_empty() || !despawned.is_empty() {
            tracing::debug!(
                target: "acacia_net::interest",
                "W9 S-H3: drained {} spawn / {} despawn interest events (no consumer registered)",
                spawned.len(),
                despawned.len()
            );
        }
    }
}

/// W9 S-H3: handshake resource for the interest queue drain.
/// Replication (or any future consumer) sets this to `Active` after
/// installing its own drain pump; the default `net_interest_drain_queues`
/// then becomes a no-op so the consumer sees every event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InterestQueueConsumer {
    /// No consumer is installed; `net_interest_drain_queues` is the
    /// default drain.
    #[default]
    None,
    /// A sibling has installed its own drain. The default drain is a
    /// no-op.
    Active,
}

impl acacia_core::Resource for InterestQueueConsumer {}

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
    if let Some(tracker) = world.get_resource_mut::<InterestTracker>() {
        for conn in to_remove {
            tracker.remove_client(conn);
        }
    }
}
