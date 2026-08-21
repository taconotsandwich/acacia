//! Live-world tests relocated from `acacia-physics2d`'s system modules. Each of
//! these constructs a real `RapierBackend2D` world (directly, or through the
//! `PhysicsWorld2D` facade), so it lives in the backend crate rather than the
//! rapier-free API crate. Pure-logic system tests stay behind in
//! `acacia-physics2d`.

mod character;
mod joints;
mod static_colliders;
mod writeback;
