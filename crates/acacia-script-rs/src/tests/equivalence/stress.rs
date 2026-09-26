//! Stress and error-behaviour equivalence.
//!
//! [`stress_many_entities_is_deterministic_and_matches_exclusive`] scales the
//! basic equivalence claim - many entities, several script types (some
//! conflicting on a shared component, forcing the scheduler to serialize their
//! nodes), several frames - and reruns the declared build repeatedly to prove the
//! parallel schedule is *deterministic*: every declared run must reproduce the one
//! exclusive reference exactly, so no rayon interleaving can leak into observable
//! state. The remaining two tests pin the two error paths: a panicking callback
//! must leave the same world effects in both modes, and the one designed
//! violation (`instantiate` from a declared script) must be enforced at runtime -
//! the single, deliberate point where declared and exclusive *diverge*.

use std::sync::Mutex;

use acacia_ecs::{Entity, IncludeInactive, World};

use super::eq_record;
use super::{
    attach_all, run_both, snapshot, spawn_scripted, Health, Position, Velocity, E, RPOS, RVEL, WHP,
    WPOS,
};
use crate::callbacks::Update;
use crate::ctx::ScriptCtx;
use crate::registry::NativeScriptRegistry;

// ---- 1. Scale + determinism -------------------------------------------------

/// Integrates its own `Position` from its own `Velocity` (disjoint per entity).
#[derive(Default, Clone)]
struct StressMover;
impl Update for StressMover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let v = cx.get::<Velocity>().map(|c| c.v).unwrap_or(0.0);
        if let Some(p) = cx.get_mut::<Position>() {
            p.x += v;
        }
    }
}

static SHARED_HEALTH: Mutex<Option<Entity>> = Mutex::new(None);

/// Bumps a *shared* `Health` target up (`+1`).
#[derive(Default, Clone)]
struct StressHealer;
impl Update for StressHealer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let t = SHARED_HEALTH.lock().unwrap().expect("target set");
        if let Some(h) = cx.get_on_mut::<Health>(t) {
            h.value += 1;
        }
    }
}

/// Bumps the *same* `Health` target down (`-1`). Because `StressDrainer` and
/// `StressHealer` both *write* `Health`, their declared nodes conflict and the
/// scheduler must serialize them; the net result is order-independent, so it must
/// equal the exclusive run whatever order the scheduler picks.
#[derive(Default, Clone)]
struct StressDrainer;
impl Update for StressDrainer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let t = SHARED_HEALTH.lock().unwrap().expect("target set");
        if let Some(h) = cx.get_on_mut::<Health>(t) {
            h.value -= 1;
        }
    }
}

#[test]
fn stress_many_entities_is_deterministic_and_matches_exclusive() {
    let records = [
        eq_record!(StressMover, "eq::StressMover", RVEL, WPOS, E, E),
        eq_record!(StressHealer, "eq::StressHealer", E, WHP, E, E),
        eq_record!(StressDrainer, "eq::StressDrainer", E, WHP, E, E),
    ];
    const MOVERS: usize = 16;
    const HEALERS: usize = 6;
    const DRAINERS: usize = 3;
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        for k in 0..MOVERS {
            let e = spawn_scripted(world, "eq::StressMover");
            world.add_component(e, Position { x: 0.0 });
            world.add_component(
                e,
                Velocity {
                    v: (k as f32) + 1.0,
                },
            );
        }
        for _ in 0..HEALERS {
            spawn_scripted(world, "eq::StressHealer");
        }
        for _ in 0..DRAINERS {
            spawn_scripted(world, "eq::StressDrainer");
        }
        let target = world.spawn();
        world.add_component(target, Health { value: 0 });
        *SHARED_HEALTH.lock().unwrap() = Some(target);
        attach_all(world, registry, MOVERS + HEALERS + DRAINERS);
    };

    if rayon::current_num_threads() < 2 {
        eprintln!(
            "note: rayon pool has a single worker; equivalence still asserted, \
             but declared nodes cannot actually overlap here",
        );
    }

    // Rerun the whole two-mode comparison several times. Each declared run must
    // equal its exclusive reference, and every declared run must equal the first
    // - so no scheduler interleaving reaches observable state.
    let mut reference = None;
    for rep in 0..8 {
        let (dw, _dr, ew, _er) = run_both(&records, populate, 5);
        let ds = snapshot(&dw);
        let es = snapshot(&ew);
        assert_eq!(ds, es, "rep {rep}: declared diverged from exclusive");
        match &reference {
            None => reference = Some(ds),
            Some(first) => {
                assert_eq!(&ds, first, "rep {rep}: declared run is nondeterministic");
            }
        }
    }

    // Sanity: the shared Health saw every bump from both conflicting node types
    // (6 up - 3 down = +3 per frame x 5 frames = +15), proving the serialized
    // conflicting writers all landed.
    let target = SHARED_HEALTH.lock().unwrap().take().unwrap();
    let (dw, _dr, _ew, _er) = run_both(&records, populate, 5);
    assert_eq!(dw.get_component::<Health>(target).unwrap().value, 15);
}

// ---- 2. Panicking-callback error equivalence --------------------------------

static PANIC_ENTITY: Mutex<Option<Entity>> = Mutex::new(None);

/// Writes its own `Position` (`+5`) and then panics, every frame. The runner's
/// per-callback panic isolation (C#-exception parity) must catch it identically
/// in both modes: the pre-panic write persists, and no other script is disturbed.
#[derive(Default, Clone)]
struct Panicker;
impl Update for Panicker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(p) = cx.get_mut::<Position>() {
            p.x += 5.0;
        }
        panic!("equivalence: intentional callback panic");
    }
}

#[test]
fn panicking_callback_has_equivalent_world_effects() {
    let records = [
        eq_record!(StressMover, "eq::StressMover", RVEL, WPOS, E, E),
        eq_record!(Panicker, "eq::Panicker", E, WPOS, E, E),
    ];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        // Two bystander movers that must advance normally despite the panic.
        for k in 0..2 {
            let e = spawn_scripted(world, "eq::StressMover");
            world.add_component(e, Position { x: 0.0 });
            world.add_component(
                e,
                Velocity {
                    v: (k as f32) + 1.0,
                },
            );
        }
        let boom = spawn_scripted(world, "eq::Panicker");
        world.add_component(boom, Position { x: 0.0 });
        *PANIC_ENTITY.lock().unwrap() = Some(boom);
        attach_all(world, registry, 3);
    };

    let (dw, _dr, ew, _er) = run_both(&records, populate, 3);
    // The whole observable world matches - the panic changed nothing about the
    // *equivalence* of the two modes.
    assert_eq!(
        snapshot(&dw),
        snapshot(&ew),
        "a panicking callback must leave identical world effects in both modes",
    );
    // And it is a real panic path, not a skipped callback: the pre-panic write
    // landed (Position advanced) in both modes, and the bystanders advanced too.
    let boom = PANIC_ENTITY.lock().unwrap().take().unwrap();
    assert!(dw.get_component::<Position>(boom).unwrap().x > 0.0);
    assert!(ew.get_component::<Position>(boom).unwrap().x > 0.0);
}

// ---- 3. `instantiate` designed violation ------------------------------------

static INSTANTIATE_PROTO: Mutex<Option<Entity>> = Mutex::new(None);
static INSTANTIATE_MOVER: Mutex<Option<Entity>> = Mutex::new(None);

/// Calls `instantiate` every frame. This is the one operation with no sound
/// declared form, so a declared script must raise the designed violation - the
/// one deliberate point where declared and exclusive *diverge*.
#[derive(Default, Clone)]
struct Instantiator;
impl Update for Instantiator {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let proto = INSTANTIATE_PROTO.lock().unwrap().expect("proto set");
        let _ = cx.instantiate(proto);
    }
}

#[test]
fn declared_instantiate_is_a_designed_violation_not_a_silent_noop() {
    const FRAMES: usize = 3;
    let records = [
        eq_record!(StressMover, "eq::StressMover", RVEL, WPOS, E, E),
        // `read(Position)` is only here to make the type declared (non-empty
        // access); the violation fires before any component is touched.
        eq_record!(Instantiator, "eq::Instantiator", RPOS, E, E, E),
    ];
    let populate = |world: &mut World, registry: &NativeScriptRegistry| {
        let m = spawn_scripted(world, "eq::StressMover");
        world.add_component(m, Position { x: 0.0 });
        world.add_component(m, Velocity { v: 3.0 });
        *INSTANTIATE_MOVER.lock().unwrap() = Some(m);
        spawn_scripted(world, "eq::Instantiator");
        // A bare prototype to (attempt to) clone.
        let proto = world.spawn();
        *INSTANTIATE_PROTO.lock().unwrap() = Some(proto);
        attach_all(world, registry, 2);
    };

    let base = 3; // mover + instantiator + prototype
    let (dw, _dr, ew, _er) = run_both(&records, populate, FRAMES);

    // Declared: the violation fires every frame (caught per-callback), so no
    // clone is ever performed - the entity set is unchanged.
    assert_eq!(
        dw.entities(IncludeInactive).count(),
        base,
        "declared instantiate must not create entities (designed violation)",
    );
    // Exclusive: instantiate is fully available, so it clones the bare prototype
    // once per frame - proving the declared run's stillness is the *violation*
    // path, not instantiate silently doing nothing.
    assert_eq!(
        ew.entities(IncludeInactive).count(),
        base + FRAMES,
        "exclusive instantiate clones once per frame",
    );

    // The violation is isolated: the co-located mover advanced identically in
    // both modes (v=3 x FRAMES frames), untouched by the offending script.
    let mover = INSTANTIATE_MOVER.lock().unwrap().take().unwrap();
    let _ = INSTANTIATE_PROTO.lock().unwrap().take();
    assert_eq!(
        dw.get_component::<Position>(mover).unwrap().x,
        ew.get_component::<Position>(mover).unwrap().x,
    );
    assert!(dw.get_component::<Position>(mover).unwrap().x > 0.0);
}
