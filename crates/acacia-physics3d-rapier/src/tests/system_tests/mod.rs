//! Tests for the `acacia-physics3d` system functions that require a live
//! rapier backend. They lived next to the systems before the backend was
//! extracted behind `PhysicsBackend3D`; the API crate can no longer construct
//! backend state, so the rapier-touching halves of those test modules moved
//! here. Pure-logic tests stayed with the systems.

mod character;
mod cleanup;
mod joints;
mod static_colliders;
mod step;
mod sync;
mod writeback;
