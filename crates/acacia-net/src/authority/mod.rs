//! Server-side authority and per-component input validation.
//!
//! Implements the `authority/` module described in
//! the design notes (Authority section ~lines 604–657):
//!
//! - [`NetworkOwner`] grants prediction authority to a `ConnectionId`. The
//!   engine does **not** enforce one-owned-entity-per-connection -- a player
//!   can simultaneously own player + vehicle + pet (Con 8 mitigation;
//!   spec ~line 631 / line 614).
//! - [`NetworkAuthorityScope`] resolves coupled-authority cases such as
//!   player-drives-vehicle: `Parent` drives the hierarchy transform,
//!   `Child` inherits and does not predict locally, `Independent` predicts
//!   on its own input frame.
//! - [`NetworkValidator`] is a per-component validator trait. New ownable
//!   entity types require no new validator code; only new component types
//!   do.
//! - Default validators ship for
//!   [`LocalTransform2D`](acacia_ecs::LocalTransform2D) and
//!   [`LocalTransform3D`](acacia_ecs::LocalTransform3D) (speed-hack
//!   detection), plus [`Velocity`] and [`Health`] (range clamp).
//! - The validation pipeline runs as the `net_validate` system set inside
//!   `LateUpdate`, scheduled before `net_sync`. It iterates `NetworkOwner`-
//!   owned entities, calls each registered validator's `validate(curr,
//!   prev)` against the previous tick's baseline, and clamps or rejects on
//!   violation. Violations are logged via `tracing::warn!`.
//!
//! Game-level anti-cheat is **out of scope**; default validators catch
//! obvious violations only. Subtle manipulation is a game concern.

mod baseline;
mod components;
mod defaults;
mod owner;
mod pipeline;
mod validator;

pub use baseline::ValidationBaseline;
pub use components::{Health, Velocity};
#[cfg(feature = "dimension-2d")]
pub use defaults::LocalTransformValidator2D;
#[cfg(feature = "dimension-3d")]
pub use defaults::LocalTransformValidator3D;
pub use defaults::{HealthValidator, VelocityValidator, register_default_validators};
pub use owner::{NetworkAuthorityScope, NetworkOwner};
pub use pipeline::{
    AuthorityPlugin, NET_VALIDATE_SET, net_authority_handle_disconnect, run_validation_once,
};
pub use validator::{
    NetworkValidator, ValidationCtx, ValidationOutcome, ValidationStats, ValidatorRegistry,
    ViolationKind,
};
