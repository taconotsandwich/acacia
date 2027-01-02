//! Cross-module contract tests: a realistic script that opts into a subset
//! of callbacks, and a zero-callback authored-data holder.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use acacia_core::engine::EntityBits;

use crate::callbacks::{OnDestroy, Start, Update};
use crate::ctx::ScriptCtx;
use crate::ctx::ScriptSeams;

/// A script that opts into a subset of the lifecycle (Start + Update +
/// OnDestroy). Compiling this at all is the trait-object/impl contract test.
#[derive(Default)]
struct Mover {
    speed: f32,
    started: bool,
    ticks: u32,
    destroyed: bool,
}

impl Start for Mover {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.started = true;
    }
}

impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.ticks += 1;
        self.speed += cx.delta_time();
    }
}

impl OnDestroy for Mover {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.destroyed = true;
    }
}

/// A struct that implements none of the lifecycle traits. It is a legal
/// script: a pure authored-data holder. This compiling is the assertion.
#[derive(Default)]
struct AuthoredOnly {
    _label: u32,
}

fn ctx() -> ScriptCtx<'static> {
    // These callback-dispatch tests never touch the world, so back the
    // context with leaked storage: the returned `ScriptCtx` holds raw
    // pointers, so its `World`/`ScriptSeams` must outlive it (a few bytes
    // leaked per test call is fine in a test binary).
    let world: &'static acacia_ecs::World = Box::leak(Box::new(acacia_ecs::World::new()));
    let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
    ScriptCtx::new(
        acacia_ecs::Entity::new(3, 1),
        0.5,
        0.02,
        12.0,
        acacia_ecs::WorldAccess::from_shared(world),
        seams,
    )
}

#[test]
fn subset_script_receives_only_its_callbacks() {
    let mut m = Mover::default();
    let mut cx = ctx();
    m.start(&mut cx);
    m.update(&mut cx);
    m.update(&mut cx);
    m.on_destroy(&mut cx);
    assert!(m.started);
    assert_eq!(m.ticks, 2);
    assert_eq!(m.speed, 1.0);
    assert!(m.destroyed);
}

#[test]
fn zero_callback_struct_is_a_legal_script() {
    // The only thing that matters is that this constructs via Default and
    // needs no lifecycle trait. If it compiles, the contract holds.
    let holder = AuthoredOnly::default();
    assert_eq!(holder._label, 0);
}
