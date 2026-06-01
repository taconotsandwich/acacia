//! The `Predicted` marker trait.
//!
//! Components opt into prediction by implementing `Predicted`. The trait
//! captures the operations reconciliation needs:
//!
//! - `apply_input` -- advance the state by one fixed step given an input.
//! - state cloning + equality, both inherited from `Clone + PartialEq`,
//!   used to take a snapshot at a given seq and compare it to a server
//!   snapshot.
//!
//! The trait is intentionally minimal. Anything more (interpolation
//! coefficients, per-axis tolerances, etc.) belongs in W5+.
//!
//! Mapping to the spec's replication attribute (5h ~line 692): a component
//! annotated `[Replicated(predict: true)]` (C#) or, equivalently, a Rust
//! `#[derive(Replicated)] #[replicated(predict)]` (replication module, sibling
//! agent) implies the type also implements `Predicted`. The replication
//! module wires per-component derives; `Predicted` is what prediction reads.
//! Until replication ships its derive, users hand-implement `Predicted`.

/// A component whose state the client predicts ahead of server confirmation.
///
/// Implementors:
/// - `Input` is the input record that drives this state forward (e.g. a
///   movement command for a player controller).
/// - `apply_input(state, input, dt)` mutates `state` in place applying one
///   fixed-step's worth of `input`. Must be **deterministic**: given the
///   same `state`, `input`, and `dt`, the result is bit-identical.
/// - `Clone` and `PartialEq` are required so reconciliation can snapshot state
///   at a given seq and compare it against the server snapshot.
///
/// **Determinism contract.** Non-determinism breaks reconciliation. Forbidden:
/// reading from external mutable globals, `Instant::now()`, RNG without
/// a seeded-per-tick PRNG, IEEE-754 operations that vary across host CPUs
/// (the platform target rules out variant ops on the x86_64/aarch64 builds
/// the engine ships on; floats are otherwise deterministic).
pub trait Predicted: Clone + PartialEq + Send + Sync + 'static {
    /// The input type this state consumes. Typically a small struct of
    /// fields like `move_x: f32, jump: bool`.
    type Input: Clone + Send + Sync + 'static;

    /// Apply one fixed-step's worth of `input` to `state`.
    ///
    /// `dt` is the fixed timestep (`FixedTimestep::fixed_delta_secs`).
    /// Implementations may ignore `dt` if the input encodes its own
    /// duration.
    fn apply_input(state: &mut Self, input: &Self::Input, dt: f32);
}
