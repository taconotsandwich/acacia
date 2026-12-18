//! `test_harness::ScriptHarness` over `#[script]` types, the way a game's
//! own tests use it: the linked scripts register themselves, a script attaches
//! from its `#[field]`s, and a declared script runs beside an exclusive one.

use acacia_ecs::{Component, ComponentClone, Resource};
use acacia_script_rs::script::{OnDestroy, ScriptCtx, Start, TimeResource, Update, script};
use acacia_script_rs::test_harness::ScriptHarness;

/// A component the script below turns.
struct Heading(f32);

impl Component for Heading {
    const CLONE: ComponentClone<Self> = ComponentClone::never();

    fn name() -> &'static str {
        "Heading"
    }
}

/// A resource the declared script below writes.
#[derive(Default)]
struct Laps(u32);

impl Resource for Laps {}

/// Turns its node's `Heading` by `rate` per second once started.
#[script]
#[derive(Default, Clone)]
struct Turner {
    #[field]
    rate: f32,
    started: bool,
}

impl Start for Turner {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.started = true;
    }
}

impl Update for Turner {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let step = self.rate * cx.delta_time();
        if let Some(heading) = cx.get_mut::<Heading>() {
            heading.0 += step;
        }
    }
}

/// Declares the one resource it writes: a lap per frame, a hundred on destroy.
#[script(access(resource_write(Laps)))]
#[derive(Default, Clone)]
struct Lapper {
    frames: u32,
}

impl Update for Lapper {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.frames += 1;
        if let Some(mut laps) = cx.resource_mut::<Laps>() {
            laps.0 += 1;
        }
    }
}

impl OnDestroy for Lapper {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        if let Some(mut laps) = cx.resource_mut::<Laps>() {
            laps.0 += 100;
        }
    }
}

#[test]
fn a_linked_script_runs_from_its_fields_on_the_harness_clock() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Heading(0.0));
    harness.attach(
        node,
        Turner {
            rate: 2.0,
            started: true,
        },
    );
    assert!(
        !harness.script::<Turner, _>(node, |turner, _| turner.started),
        "only the #[field] carries over"
    );
    harness.ctx(node, |cx| cx.resource_mut::<TimeResource>().unwrap().delta_time = 0.25);
    for _ in 0..3 {
        harness.update();
    }
    assert_eq!(harness.ctx(node, |cx| cx.get::<Heading>().unwrap().0), 1.5);
    assert!(harness.script::<Turner, _>(node, |turner, _| turner.started));
}

#[test]
fn a_declared_script_runs_and_tears_down_on_the_harness() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(Laps::default());
    let node = harness.spawn();
    harness.attach(node, Lapper::default());
    harness.update();
    harness.update();
    assert_eq!(harness.script::<Lapper, _>(node, |lapper, _| lapper.frames), 2);
    harness.destroy(node);
    let keeper = harness.spawn();
    assert_eq!(harness.ctx(keeper, |cx| cx.resource::<Laps>().unwrap().0), 102);
}
