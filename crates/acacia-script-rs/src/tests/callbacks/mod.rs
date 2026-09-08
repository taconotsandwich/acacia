#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use super::*;
use crate::ScriptSeams;
use acacia_ecs::{Entity, World, WorldAccess};

/// A context for pure callback-dispatch tests, which never touch the world.
/// It is backed by leaked storage because `ScriptCtx` holds raw pointers, so
/// its `World`/`ScriptSeams` must outlive it (a few bytes per test call).
fn dispatch_ctx(entity: Entity) -> ScriptCtx<'static> {
    let world: &'static World = Box::leak(Box::new(World::new()));
    let seams: &'static ScriptSeams = Box::leak(Box::new(ScriptSeams::default()));
    ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(world),
        seams,
    )
}

/// Implements all eight callbacks; records the order they fire in. Proves
/// the full trait surface is implementable on one type with the exact
/// `fn <snake>(&mut self, cx: &mut ScriptCtx)` shape.
#[derive(Default)]
struct FullScript {
    log: Vec<&'static str>,
}

impl Awake for FullScript {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("awake");
    }
}
impl OnEnable for FullScript {
    fn on_enable(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("on_enable");
    }
}
impl Start for FullScript {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("start");
    }
}
impl Update for FullScript {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("update");
    }
}
impl FixedUpdate for FullScript {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("fixed_update");
    }
}
impl LateUpdate for FullScript {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("late_update");
    }
}
impl OnDisable for FullScript {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("on_disable");
    }
}
impl OnDestroy for FullScript {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        self.log.push("on_destroy");
    }
}

#[test]
fn full_lifecycle_surface_is_implementable_and_callable() {
    let mut s = FullScript::default();
    let mut cx = dispatch_ctx(Entity::new(0, 1));
    s.awake(&mut cx);
    s.on_enable(&mut cx);
    s.start(&mut cx);
    s.update(&mut cx);
    s.fixed_update(&mut cx);
    s.late_update(&mut cx);
    s.on_disable(&mut cx);
    s.on_destroy(&mut cx);
    assert_eq!(
        s.log,
        [
            "awake",
            "on_enable",
            "start",
            "update",
            "fixed_update",
            "late_update",
            "on_disable",
            "on_destroy",
        ]
    );
}

/// A callback trait can be used as a trait object, confirming object safety
/// (each method takes `&mut self` + one `&mut` arg and returns unit).
#[test]
fn callback_traits_are_object_safe() {
    let mut s = FullScript::default();
    let obj: &mut dyn Update = &mut s;
    let mut cx = dispatch_ctx(Entity::new(1, 1));
    obj.update(&mut cx);
    assert_eq!(s.log, ["update"]);
}
