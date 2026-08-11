//! Validation pipeline system + plugin.
//!
//! The pipeline runs once per server tick, in `LateUpdate` inside the
//! `NET_VALIDATE_SET` system set, scheduled to run **before** `net_sync`
//! (the per-W3 deviation #3 ordering rule). On each tick:
//!
//! 1. Snapshot the registered tick `dt` from the `Time` resource (if
//!    present) or fall back to 1/60.
//! 2. Iterate every entity that has a `NetworkOwner` component.
//! 3. For each registered validator (keyed by `ComponentTypeId`), call
//!    `validate(curr, prev)` against the per-entity baseline.
//! 4. Apply the outcome: clamp or restore.
//!
//! The system itself is exclusive (`&mut World`) because validators may
//! mutate components and need mutable component access. The
//! `ValidatorRegistry` and `ValidationBaseline` resources are read /
//! written via the world.

use std::collections::HashSet;

use acacia_app::{App, Plugin};
use acacia_core::ComponentTypeId;
use acacia_ecs::{Phase, Resource, World};

use crate::authority::baseline::ValidationBaseline;
use crate::authority::defaults::register_default_validators;
use crate::authority::owner::{NetworkAuthorityScope, NetworkOwner};
use crate::authority::validator::{
    ValidationRunResult, ValidationStats, ValidatorContext, ValidatorRegistry, ValidatorRunFn,
};
use crate::core::net::ConnectionId;

/// Named system set inside `LateUpdate` for the validation pipeline.
/// Scheduled with `configure_set_order(LateUpdate, NET_VALIDATE_SET,
/// "net_sync")` so validation runs before NetSync per W3 deviation #3.
pub const NET_VALIDATE_SET: &str = "net_validate";

/// Default authority tick dt when no `Time` resource is registered. 60Hz.
const DEFAULT_DT: f32 = 1.0 / 60.0;

#[derive(Default)]
struct ValidationScratch {
    owned: Vec<(acacia_core::Entity, ConnectionId)>,
    runners: Vec<(ComponentTypeId, ValidatorRunFn)>,
}

impl Resource for ValidationScratch {}

/// Engine plugin that installs the authority pipeline.
///
/// On `build`:
///   - registers the `ValidatorRegistry` resource (populated with the
///     default validators).
///   - registers the `ValidationBaseline` resource.
///   - registers `NetworkOwner` and `NetworkAuthorityScope` on the world.
///   - installs the validation exclusive system in `LateUpdate` (set
///     name `NET_VALIDATE_SET`), ordered before `net_sync`.
pub struct AuthorityPlugin {
    /// If false, the plugin installs only the resources and components,
    /// skipping the system. Tests use this to drive validation manually.
    install_system: bool,
    /// Optionally override the tick dt; otherwise the system uses
    /// `DEFAULT_DT`. The pipeline reads this on every tick.
    dt: f32,
    /// Tick-time per-context knobs. The plugin captures sensible
    /// defaults; gameplay code can override by registering a custom
    /// `ValidationConfig` resource (future work).
    max_speed: f32,
    max_velocity: f32,
    max_health: f32,
}

impl AuthorityPlugin {
    pub fn new() -> Self {
        Self {
            install_system: true,
            dt: DEFAULT_DT,
            max_speed: 50.0,
            max_velocity: 100.0,
            max_health: 1000.0,
        }
    }

    /// Skip system installation; install only the resources / component
    /// registrations. Tests use this so the validation step runs only
    /// when the test calls [`run_validation_once`].
    pub fn without_system(mut self) -> Self {
        self.install_system = false;
        self
    }

    /// Override the simulation dt. Default: 1/60.
    pub fn with_dt(mut self, dt: f32) -> Self {
        self.dt = dt;
        self
    }

    /// Override per-tick context knobs.
    pub fn with_max_speed(mut self, v: f32) -> Self {
        self.max_speed = v;
        self
    }

    pub fn with_max_velocity(mut self, v: f32) -> Self {
        self.max_velocity = v;
        self
    }

    pub fn with_max_health(mut self, v: f32) -> Self {
        self.max_health = v;
        self
    }
}

impl Default for AuthorityPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for AuthorityPlugin {
    fn build(&self, app: &mut App) {
        // Resources.
        if app.world.get_resource::<ValidatorRegistry>().is_none() {
            let mut reg = ValidatorRegistry::new();
            register_default_validators(&mut reg);
            app.add_resource(reg);
        }
        if app.world.get_resource::<ValidationBaseline>().is_none() {
            app.add_resource(ValidationBaseline::new());
        }
        if app.world.get_resource::<ValidationStats>().is_none() {
            app.add_resource(ValidationStats::default());
        }

        // Component registrations. Without these, `World::iter_component`
        // for `NetworkOwner` returns nothing.
        app.world.register_component::<NetworkOwner>("NetworkOwner");
        app.world
            .register_component::<NetworkAuthorityScope>("NetworkAuthorityScope");

        if self.install_system {
            let dt = self.dt;
            let max_speed = self.max_speed;
            let max_velocity = self.max_velocity;
            let max_health = self.max_health;
            app.add_exclusive_system_to_set(
                Phase::LateUpdate,
                NET_VALIDATE_SET,
                move |world: &mut World| {
                    run_validation(world, dt, max_speed, max_velocity, max_health);
                },
            );
            // Per-connection cleanup on disconnect (W4.5 B2): when a client
            // disconnects, forget baselines for entities they owned. Without
            // this, `ValidationBaseline` retains entries indefinitely for
            // entities still carrying `NetworkOwner(stale_conn)`.
            app.add_exclusive_system_to_set(
                Phase::EarlyUpdate,
                NET_VALIDATE_SET,
                net_authority_handle_disconnect,
            );
            // Marker for spec-compliant ordering: `net_validate` runs before
            // `net_sync` in LateUpdate, and its disconnect cleanup runs after
            // `net_drain` in EarlyUpdate.
            app.schedule.add_system_to_set(
                Phase::LateUpdate,
                NET_VALIDATE_SET,
                net_validate_marker,
            );
            app.schedule
                .configure_set_order(Phase::EarlyUpdate, "net_drain", NET_VALIDATE_SET);
            app.schedule
                .configure_set_order(Phase::LateUpdate, NET_VALIDATE_SET, "net_sync");
        }
    }
}

/// Drop validation baselines for entities owned by departed connections.
///
/// Reads `NetEvent::Disconnected` from the ECS event queue, then iterates
/// every entity carrying `NetworkOwner` to find rows whose owner matches.
/// Each match's baselines are dropped via `ValidationBaseline::forget_entity`.
pub fn net_authority_handle_disconnect(world: &mut World) {
    use crate::core::net::{ConnectionId, NetEvent};
    let lost: Vec<ConnectionId> = match world.read_events::<NetEvent>() {
        Some(events) => events
            .iter()
            .filter_map(|ev| match ev {
                NetEvent::Disconnected { conn, .. } => Some(*conn),
                _ => None,
            })
            .collect(),
        None => Vec::new(),
    };
    if lost.is_empty() {
        return;
    }
    let lost_set: std::collections::HashSet<ConnectionId> = lost.into_iter().collect();
    // Snapshot the (entity, owner) tuples to avoid borrow-checker conflicts.
    let mut affected: Vec<acacia_core::Entity> = Vec::new();
    for (entity, owner) in world.iter_component::<NetworkOwner>() {
        if lost_set.contains(&owner.0) {
            affected.push(entity);
        }
    }
    if affected.is_empty() {
        return;
    }
    if let Some(baseline) = world.get_resource::<ValidationBaseline>() {
        for entity in affected {
            baseline.forget_entity(entity);
        }
    }
}

/// Marker system installed in `NET_VALIDATE_SET`. The real work is the
/// exclusive system above; this exists so the named-set ordering APIs
/// have something to address (mirrors the `net_drain_marker` /
/// `net_flush_marker` pattern in `core/plugin.rs`).
fn net_validate_marker(_: acacia_ecs::ResMut<ValidatorRegistry>) {}

/// Run one validation pass. The plugin's installed exclusive system
/// delegates here; tests using [`AuthorityPlugin::without_system`] can
/// call this directly via [`run_validation_once`].
fn run_validation(world: &mut World, dt: f32, max_speed: f32, max_velocity: f32, max_health: f32) {
    let mut pass_stats = ValidationStats {
        passes: 1,
        ..ValidationStats::default()
    };
    let mut scratch = world
        .resources_mut()
        .remove::<ValidationScratch>()
        .unwrap_or_default();

    // Step 1: collect (entity, owner) tuples up front. We cannot iterate
    // components AND mutate them in the same borrow, so we snapshot
    // entity identity into a buffer.
    scratch.owned.clear();
    scratch.owned.extend(
        world
            .iter_component::<NetworkOwner>()
            .map(|(entity, owner)| (entity, owner.0)),
    );
    pass_stats.owned_entities_seen = scratch.owned.len() as u64;
    if scratch.owned.is_empty() {
        finish_validation_pass(world, scratch, pass_stats);
        return;
    }

    // Step 2: snapshot the runner list. Each runner is an Arc<dyn Fn>,
    // cheap to clone. We deduplicate by ComponentTypeId so a single
    // (entity, T) tuple is validated once per tick even if the registry
    // receives duplicates (shouldn't happen, but defensive).
    scratch.runners.clear();
    {
        let reg = world.resource::<ValidatorRegistry>();
        let mut seen = HashSet::new();
        scratch
            .runners
            .extend(reg.runners.iter().filter_map(|(cid, runner)| {
                if seen.insert(*cid) {
                    Some((*cid, runner.clone()))
                } else {
                    None
                }
            }));
    }
    if scratch.runners.is_empty() {
        finish_validation_pass(world, scratch, pass_stats);
        return;
    }

    // Step 3: run each runner on each owned entity. The runner closes
    // over `&mut World` and the per-tick context.
    //
    // We need the baseline resource via shared ref while we hold &mut
    // World. To do that, we briefly extract the baseline out of the
    // resources by temporarily replacing it with an empty one, run the
    // validations, then put the original baseline back. (The `World`'s
    // resources are not `Sync` in a way that lets us hold both at once
    // through a borrow checker.)
    let baseline = world
        .resources_mut()
        .remove::<ValidationBaseline>()
        .unwrap_or_default();
    for (entity, owner) in scratch.owned.iter().copied() {
        let ctx = ValidatorContext {
            dt,
            max_speed,
            max_velocity,
            max_health,
            owner,
            baseline: &baseline,
        };
        for (_cid, runner) in scratch.runners.iter() {
            pass_stats.validator_invocations += 1;
            match runner(world, entity, &ctx) {
                ValidationRunResult::MissingComponent => pass_stats.missing_components += 1,
                ValidationRunResult::SeededBaseline => pass_stats.baselines_seeded += 1,
                ValidationRunResult::Accepted => pass_stats.accepted += 1,
                ValidationRunResult::Clamped => pass_stats.clamped += 1,
                ValidationRunResult::Rejected => pass_stats.rejected += 1,
            }
        }
    }
    world.resources_mut().insert(baseline);
    finish_validation_pass(world, scratch, pass_stats);
}

fn finish_validation_pass(
    world: &mut World,
    scratch: ValidationScratch,
    pass_stats: ValidationStats,
) {
    world.resources_mut().insert(scratch);
    merge_validation_stats(world, pass_stats);
}

fn merge_validation_stats(world: &mut World, delta: ValidationStats) {
    if let Some(stats) = world.get_resource_mut::<ValidationStats>() {
        stats.passes += delta.passes;
        stats.owned_entities_seen += delta.owned_entities_seen;
        stats.validator_invocations += delta.validator_invocations;
        stats.missing_components += delta.missing_components;
        stats.baselines_seeded += delta.baselines_seeded;
        stats.accepted += delta.accepted;
        stats.clamped += delta.clamped;
        stats.rejected += delta.rejected;
    }
}

/// Convenience helper for tests using `AuthorityPlugin::without_system`.
///
/// Runs one validation pass with the default per-tick knobs. Production
/// callers should use the installed exclusive system instead so the
/// plugin's configured knobs apply.
#[doc(hidden)]
pub fn run_validation_once(world: &mut World, dt: f32) {
    run_validation(world, dt, 50.0, 100.0, 1000.0)
}

#[cfg(all(test, feature = "dimension-3d"))]
mod tests {
    use super::*;
    use crate::authority::components::{Health, Velocity};
    use crate::authority::validator::{ValidationStats, ValidatorRegistry};
    use crate::core::net::ConnectionId;
    use acacia_ecs::{LocalTransform3D, World};
    use glam::Vec3;

    fn world_with_defaults() -> World {
        let mut w = World::new();
        w.register_component::<NetworkOwner>("NetworkOwner");
        w.register_component::<LocalTransform3D>("LocalTransform3D");
        w.register_component::<Velocity>("Velocity");
        w.register_component::<Health>("Health");
        w.insert_resource({
            let mut r = ValidatorRegistry::new();
            register_default_validators(&mut r);
            r
        });
        w.insert_resource(ValidationBaseline::new());
        w.insert_resource(ValidationStats::default());
        w
    }

    #[test]
    fn validation_skips_unowned_entities() {
        let mut w = world_with_defaults();
        let e = w.spawn();
        w.add_component(e, LocalTransform3D::identity());
        // First tick to populate the baseline.
        run_validation_once(&mut w, 1.0 / 60.0);
        // No NetworkOwner -> no baseline recorded.
        let bl = w.resource::<ValidationBaseline>();
        assert_eq!(bl.len(), 0);
    }

    #[test]
    fn first_tick_seeds_baseline_no_clamping() {
        let mut w = world_with_defaults();
        let e = w.spawn();
        w.add_component(e, NetworkOwner(ConnectionId(1)));
        w.add_component(e, LocalTransform3D::identity());
        // First tick: no baseline yet, system records the current value
        // and skips validation.
        run_validation_once(&mut w, 1.0 / 60.0);
        let bl = w.resource::<ValidationBaseline>();
        let stored = bl.get_typed::<LocalTransform3D>(e).expect("baseline set");
        assert_eq!(stored.position, Vec3::ZERO);
        let stats = w.resource::<ValidationStats>();
        assert_eq!(stats.baselines_seeded, 1);
    }

    #[test]
    fn speed_hack_rejected_to_baseline() {
        let mut w = world_with_defaults();
        let e = w.spawn();
        w.add_component(e, NetworkOwner(ConnectionId(1)));
        w.add_component(e, LocalTransform3D::identity());

        // Tick 1: seeds baseline at origin.
        run_validation_once(&mut w, 1.0 / 60.0);

        // Teleport: 100m in 1ms. 50 m/s * 0.001s = 0.05 m allowed.
        if let Some(t) = w.get_component_mut::<LocalTransform3D>(e) {
            t.position = Vec3::new(100.0, 0.0, 0.0);
        }
        run_validation(&mut w, 0.001, 50.0, 100.0, 1000.0);

        // Validator rejects -> position restored to baseline (ZERO).
        let after = w.get_component::<LocalTransform3D>(e).expect("present");
        assert_eq!(after.position, Vec3::ZERO);
        let stats = w.resource::<ValidationStats>();
        assert_eq!(stats.rejected, 1);
    }

    #[test]
    fn health_negative_clamped_to_zero() {
        let mut w = world_with_defaults();
        let e = w.spawn();
        w.add_component(e, NetworkOwner(ConnectionId(1)));
        w.add_component(e, Health::full(100.0));

        run_validation_once(&mut w, 1.0 / 60.0);

        if let Some(h) = w.get_component_mut::<Health>(e) {
            h.current = -10.0;
        }
        run_validation_once(&mut w, 1.0 / 60.0);
        let after = w.get_component::<Health>(e).expect("present");
        assert_eq!(after.current, 0.0);
        assert_eq!(after.max, 100.0);
        let stats = w.resource::<ValidationStats>();
        assert_eq!(stats.clamped, 1);
    }
}
