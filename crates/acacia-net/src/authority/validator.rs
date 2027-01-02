//! `NetworkValidator` trait and supporting types.
//!
//! Validation is per-component, not per-entity. New
//! ownable entity types require no new validator code; only new component
//! types do. A Rust script is validated like a component, by its whole state.
//! The validation pipeline calls `validate(curr, prev, dt, ctx)` once per
//! (owned entity, registered component) tuple per tick on the server, before
//! either replication path emits.
//!
//! On violation a validator can either `Clamp` the value to a safe
//! replacement (typical for out-of-range numeric inputs) or `Reject` the
//! delta entirely (typical for impossible deltas like a speed hack -- the
//! baseline is restored). The default `validate` impl is a pure check;
//! validators that want to mutate the candidate value into a clamped one
//! also override `clamp`.

use acacia_core::engine::EntityBits;
use std::any::TypeId;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::Component;
use acacia_ecs::World;

use crate::authority::baseline::ValidationBaseline;
use crate::core::net::ConnectionId;

/// Per-tick context passed to every validator invocation. Holds knobs the
/// engine ships with sensible defaults but games can override.
#[derive(Clone)]
pub struct ValidationCtx<'a> {
    /// Maximum world-space speed in meters/second for the
    /// `Transform2D` and `Transform3D` validators. Default: 50.0.
    pub max_speed: f32,
    /// Maximum allowed `Velocity` magnitude in meters/second. Default: 100.0.
    pub max_velocity: f32,
    /// Maximum legal `Health::current` value. Health is clamped to
    /// `[0.0, max_health]`. Default: 1000.0.
    pub max_health: f32,
    /// The entity being validated. Useful for context-aware validators
    /// (e.g. cross-component checks via `world`).
    pub entity: Entity,
    /// The connection that owns the entity being validated.
    pub owner: ConnectionId,
    /// World handle for cross-component lookups. Validators must not
    /// mutate; mutation goes through the returned [`ViolationKind`] /
    /// clamp value.
    pub world: &'a World,
}

impl ValidationCtx<'_> {
    /// Construct a defaults-only context. Tests and pure-validator unit
    /// tests use this; the pipeline assembles real contexts internally.
    pub fn defaults(world: &World) -> ValidationCtx<'_> {
        ValidationCtx {
            max_speed: 50.0,
            max_velocity: 100.0,
            max_health: 1000.0,
            entity: Entity::PLACEHOLDER,
            owner: ConnectionId(0),
            world,
        }
    }
}

/// Kinds of validation violation. The pipeline maps each variant to one of
/// the two outcomes (clamp or reject).
#[derive(Debug, Clone, PartialEq)]
pub enum ViolationKind {
    /// Distance moved exceeds `ctx.max_speed * dt`. Always rejected
    /// (baseline restored).
    SpeedHack,
    /// Velocity magnitude exceeds `ctx.max_velocity`. Clamped.
    OverSpeed,
    /// Health out of `[0, max_health]`. Clamped into range.
    HealthRange,
    /// Catch-all for game-defined violation kinds. The pipeline treats
    /// this as `Reject`.
    Other(&'static str),
}

impl ViolationKind {
    /// Map a violation kind to the pipeline's response.
    pub fn outcome(&self) -> ValidationOutcome {
        match self {
            ViolationKind::SpeedHack => ValidationOutcome::Reject,
            ViolationKind::OverSpeed => ValidationOutcome::Clamp,
            ViolationKind::HealthRange => ValidationOutcome::Clamp,
            ViolationKind::Other(_) => ValidationOutcome::Reject,
        }
    }
}

/// What the pipeline does in response to a violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationOutcome {
    /// Replace the candidate value with a safe clamped value provided by
    /// the validator's [`NetworkValidator::clamp`] method.
    Clamp,
    /// Restore the baseline (previous) value. The candidate is discarded.
    Reject,
}

/// Runtime counters for the authority validation pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationStats {
    pub passes: u64,
    pub owned_entities_seen: u64,
    pub validator_invocations: u64,
    pub missing_components: u64,
    pub baselines_seeded: u64,
    pub accepted: u64,
    pub clamped: u64,
    pub rejected: u64,
}

impl Resource for ValidationStats {}

/// Per-component server-side validator.
///
/// Implementors live in either the engine (default validators in
/// `defaults.rs`) or game code. Both must be registered with the
/// [`ValidatorRegistry`] resource for the pipeline to run them.
///
/// `validate` is a pure check: it returns `Ok(())` if the candidate value
/// is acceptable, or `Err(ViolationKind)` otherwise. The pipeline maps the
/// violation kind to either `Clamp` (call `clamp` for a safe replacement)
/// or `Reject` (restore the baseline).
pub trait NetworkValidator: Component {
    /// Validate a candidate value against its prior-tick baseline.
    fn validate(&self, prev: &Self, dt: f32, ctx: &ValidationCtx<'_>) -> Result<(), ViolationKind>;

    /// Produce a clamped value when `validate` returns `Err(kind)` and
    /// `kind.outcome() == ValidationOutcome::Clamp`. The default
    /// implementation returns the previous (safe) value, which is
    /// conservative but always correct.
    fn clamp(&self, prev: &Self, _ctx: &ValidationCtx<'_>) -> Self
    where
        Self: Clone,
    {
        prev.clone()
    }
}

// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

/// Type-erased per-component runner. Closes over the concrete `T` so the
/// pipeline can dispatch without knowing the validator types at compile
/// time. Takes the column that [`RegisteredValidator::column`] found for `T`.
pub(crate) type ValidatorRunFn = Arc<
    dyn Fn(&mut World, Entity, ComponentTypeId, &ValidatorContext<'_>) -> ValidationRunResult + Send + Sync + 'static,
>;

/// One registered validator type.
pub(crate) struct RegisteredValidator {
    /// Finds the column that holds the type's values in a world. A pass asks
    /// once, not once per entity.
    pub(crate) column: fn(&World) -> ComponentTypeId,
    pub(crate) run: ValidatorRunFn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ValidationRunResult {
    MissingComponent,
    SeededBaseline,
    Accepted,
    Clamped,
    Rejected,
}

/// Inner context the registered runner receives. Mirrors `ValidationCtx`
/// but is unaware of the world borrow lifetime gymnastics.
pub(crate) struct ValidatorContext<'a> {
    pub dt: f32,
    pub max_speed: f32,
    pub max_velocity: f32,
    pub max_health: f32,
    pub owner: ConnectionId,
    pub baseline: &'a ValidationBaseline,
}

/// Registry of per-component validators. Lives as a resource and is
/// populated at plugin construction (via
/// [`crate::authority::register_default_validators`]) or by game code
/// adding custom validators.
pub struct ValidatorRegistry {
    pub(crate) runners: HashMap<ComponentTypeId, RegisteredValidator>,
    /// Stable Rust `TypeId` lookup is used by the baseline storage to key
    /// each component without re-resolving the dynamic id.
    pub(crate) rust_to_component: HashMap<TypeId, ComponentTypeId>,
}

impl ValidatorRegistry {
    pub fn new() -> Self {
        Self {
            runners: HashMap::new(),
            rust_to_component: HashMap::new(),
        }
    }

    /// Register a validator for `T`, a component or a Rust script. Replaces
    /// any prior registration for the same `T`.
    pub fn register<T>(&mut self)
    where
        T: NetworkValidator + Clone + Send + Sync + 'static,
    {
        let comp_id = ComponentTypeId::of::<T>();
        self.rust_to_component.insert(TypeId::of::<T>(), comp_id);
        self.runners.insert(
            comp_id,
            RegisteredValidator {
                column: column_of::<T>,
                run: Arc::new(run_one::<T>),
            },
        );
    }

    /// Number of registered validators.
    pub fn len(&self) -> usize {
        self.runners.len()
    }

    /// True when no validators are registered.
    pub fn is_empty(&self) -> bool {
        self.runners.is_empty()
    }
}

impl Default for ValidatorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ValidatorRegistry {}

/// The column of `T`'s values in `world`. The script registry issues a Rust
/// script's column an id of its own; any other component's id is that of its
/// Rust type.
fn column_of<T: Component>(world: &World) -> ComponentTypeId {
    #[cfg(feature = "native-script-replication")]
    if let Some(column) = world
        .get_resource::<crate::replication::script::NativeScriptReplication>()
        .and_then(|native| {
            native
                .registry
                .get(acacia_scripting_core::ScriptTypeId::from_name(T::name()))?
                .component_type_id()
        })
    {
        return column;
    }
    #[cfg(not(feature = "native-script-replication"))]
    let _ = world;
    ComponentTypeId::of::<T>()
}

/// Run a single validator on a single (entity, T) tuple. Reads the
/// baseline, calls validate, applies the outcome, and updates the baseline
/// snapshot if the value changed.
fn run_one<T>(
    world: &mut World,
    entity: Entity,
    column: ComponentTypeId,
    ctx: &ValidatorContext<'_>,
) -> ValidationRunResult
where
    T: NetworkValidator + Clone + Send + Sync + 'static,
{
    // Snapshot the current value (clone so we can drop the borrow on world
    // before issuing the validation call, which itself reads world).
    let current: T = match world
        .component_row_by_id(entity, column)
        .and_then(|row| row.typed::<T>().cloned())
    {
        Some(v) => v,
        None => return ValidationRunResult::MissingComponent,
    };
    // Read the baseline. If there is none, this is the first tick we are
    // seeing this (entity, T); we cannot validate without a baseline, so
    // we just record the current value and return.
    let prev_opt: Option<T> = ctx.baseline.get_typed::<T>(entity);
    let prev = match prev_opt {
        Some(p) => p,
        None => {
            ctx.baseline.put_typed::<T>(entity, current);
            return ValidationRunResult::SeededBaseline;
        }
    };

    // Run validation in a sub-scope so the shared borrow on `world`
    // ends before we may need a mutable borrow.
    let result = {
        let validation_ctx = ValidationCtx {
            max_speed: ctx.max_speed,
            max_velocity: ctx.max_velocity,
            max_health: ctx.max_health,
            entity,
            owner: ctx.owner,
            world: &*world,
        };
        match current.validate(&prev, ctx.dt, &validation_ctx) {
            Ok(()) => Ok(()),
            Err(kind) => {
                let outcome = kind.outcome();
                tracing::warn!(
                    target: "acacia_net",
                    "validation violation on entity {:?} owner {:?}: {:?} -> {:?}",
                    entity,
                    ctx.owner,
                    kind,
                    outcome
                );
                let replacement = match outcome {
                    ValidationOutcome::Reject => prev.clone(),
                    ValidationOutcome::Clamp => current.clamp(&prev, &validation_ctx),
                };
                Err((outcome, replacement))
            }
        }
    };

    match result {
        Ok(()) => {
            ctx.baseline.put_typed::<T>(entity, current);
            ValidationRunResult::Accepted
        }
        Err((outcome, replacement)) => {
            // The mutable row marks the value changed, which is how
            // replication finds it.
            if let Some(mut row) = world.component_row_mut_by_id(entity, column)
                && let Some(slot) = row.typed_mut::<T>()
            {
                *slot = replacement.clone();
            }
            ctx.baseline.put_typed::<T>(entity, replacement);
            match outcome {
                ValidationOutcome::Clamp => ValidationRunResult::Clamped,
                ValidationOutcome::Reject => ValidationRunResult::Rejected,
            }
        }
    }
}
