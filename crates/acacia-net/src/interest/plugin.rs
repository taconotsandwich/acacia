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
/// The single installed system is an exclusive system. It uses the W10
/// three-phase tracker API (`plan_update` -> `resolve_custom` ->
/// `apply_update`) so that the `&mut InterestTracker` borrow and the
/// `&World` borrow required by `NetworkRelevancy::Custom` predicates
/// never overlap; this avoids the structural Stacked-Borrows violation
/// the prior raw-pointer "split-borrow" pattern had.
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

        // Single exclusive system that drives the W10 three-phase
        // `InterestTracker` update (plan / resolve_custom / apply). The
        // phases keep the `&mut InterestTracker` borrow and the `&World`
        // borrow non-overlapping so `NetworkRelevancy::Custom` predicates
        // can still receive a real `&World` without aliasing the tracker
        // resource.
        app.add_exclusive_system_to_set(Phase::LateUpdate, "net_interest", net_interest_update);

        // W9 S-H3: drain the spawn/despawn queues at the end of
        // LateUpdate. The queues otherwise grow without bound on
        // long-running servers with high entity churn. See
        // [`net_interest_drain_queues`] for the consumer-handshake.
        app.add_resource(InterestQueueConsumer::default());
        app.add_exclusive_system_to_set(
            Phase::LateUpdate,
            "net_interest",
            net_interest_drain_queues,
        );

        // Disconnect handler: clean up per-connection state (relevancy sets
        // + view origins) for any client that has disconnected since the
        // last frame. Without this, `client_sets[conn]` would leak entries
        // for the lifetime of the process.
        app.add_exclusive_system_to_set(
            Phase::EarlyUpdate,
            "net_interest",
            net_interest_handle_disconnect,
        );

        // Register the net_interest marker in LateUpdate so set ordering
        // APIs can reference it by name.
        app.schedule
            .add_system_to_set(Phase::LateUpdate, "net_interest", net_interest_marker);

        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "net_drain", "net_interest");
        // Declare ordering: net_interest before net_sync.
        app.schedule
            .configure_set_order(Phase::LateUpdate, "net_interest", "net_sync");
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
/// Exclusive system. The previous implementation used a raw-pointer
/// "split-borrow" cast to synthesise `&mut InterestTracker` from
/// `world.resource_mut` while simultaneously reborrowing `&world` for
/// `NetworkRelevancy::Custom` predicate evaluation. That pattern is
/// undefined behaviour under Stacked Borrows: the tracker lives inside
/// `World::resources`, so the `&World` reborrow aliases the tracker
/// that the synthesised `&mut` claims to own exclusively. `miri` flags
/// it.
///
/// The fix is structural rather than a safety comment: split the tick
/// into three non-overlapping borrow phases.
///
/// 1. Phase 1 (`plan_update`): take `&InterestTracker` from `&world`,
///    compute candidate sets and clone the `Arc<dyn Fn>` for every
///    `Custom` predicate that still needs a `&World` to decide. The
///    plan is owned, so the `&world` borrow ends at the call boundary.
/// 2. Phase 2 (`InterestUpdatePlan::resolve_custom(&world)`): no
///    tracker borrow is live; evaluate each `Custom` predicate against
///    a fresh `&world` shared borrow.
/// 3. Phase 3 (`apply_update`): re-acquire `&mut InterestTracker` from
///    `&mut world` and apply the resolved plan, producing spawn /
///    despawn queue entries. No `&world` reborrow is live at this point.
///
/// Each phase holds at most one of `&world` / `&mut world.resource(T)`
/// at a time, which is what Stacked Borrows requires.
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
        let tracker = world.resource_mut::<InterestTracker>();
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
    world
        .resource_mut::<InterestTracker>()
        .apply_update(resolved);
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
        Some(consumer) if *consumer == InterestQueueConsumer::Active,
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
