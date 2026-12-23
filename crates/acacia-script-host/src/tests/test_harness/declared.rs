//! A declared script runs over its declared view, as it runs in a game: what
//! it declared it reaches, what it did not raises a `Violation`, and a
//! declaration naming what the test never added fails the frame pass after
//! its attach. A declared script the test never attaches needs nothing.

use alloc::vec::Vec;

use acacia_ecs::Entity;

use super::{Position, Score, script_component};
use crate::callbacks::Update;
use crate::ctx::ScriptCtx;
use crate::export::{access_list, access_name};
use crate::field_access::{CaptureScriptFields, ScriptFieldValues};
use crate::registry::records::{AccessList, AccessName, ScriptRecord};
use crate::test_harness::ScriptHarness;
use crate::test_support::registry_of;

static POSITION: [AccessName; 1] = [access_name("Position")];
static TOUCHES_POSITION: AccessList = access_list(&POSITION);

/// A record with the real callback slots of `$ty` and the component reads and
/// writes it declares.
macro_rules! declared_record {
    ($ty:ty, $reads:expr, $writes:expr) => {{
        use crate::export::*;
        let slots: [crate::registry::records::OptCallbackThunk; 14] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_quit_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_gained_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_lost_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_suspended_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_resumed_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_low_memory_slot(),
        ];
        make_record::<$ty>(
            <$ty as ::acacia_ecs::Component>::name(),
            deserialize_thunk::<$ty>,
            slots,
            [$reads, $writes, EMPTY_ACCESS, EMPTY_ACCESS, EMPTY_ACCESS],
            EMPTY_FIELDS,
        )
    }};
}

/// Declares `write(Position)` and moves it by one each frame.
#[derive(Default, Clone)]
struct Mover;

script_component!(Mover);

impl CaptureScriptFields for Mover {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        Vec::new()
    }
}

impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        cx.get_mut::<Position>().expect("Mover's node has a Position").0 += 1.0;
    }
}

/// Declares `read(Position)`, then reads the `Score` resource it never
/// declared.
#[derive(Default, Clone)]
struct Peeker {
    seen: Option<i32>,
}

script_component!(Peeker);

impl CaptureScriptFields for Peeker {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        Vec::new()
    }
}

impl Update for Peeker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.seen = cx.resource::<Score>().map(|score| score.0);
    }
}

fn records() -> [ScriptRecord; 2] {
    [
        declared_record!(Mover, EMPTY_ACCESS, TOUCHES_POSITION),
        declared_record!(Peeker, TOUCHES_POSITION, EMPTY_ACCESS),
    ]
}

/// A harness running the two declared scripts, with one node carrying a
/// `Position` at zero.
fn declared() -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::from_registry(registry_of(&records()));
    let node = harness.spawn();
    harness.add_component(node, Position(0.0));
    (harness, node)
}

#[test]
fn a_declared_script_reaches_what_it_declared() {
    let (mut harness, node) = declared();
    harness.attach(node, Mover);
    harness.update();
    harness.update();
    assert_eq!(harness.ctx(node, |cx| cx.get::<Position>().unwrap().0), 2.0);
}

#[test]
#[should_panic(expected = "`harness_game::Peeker::update` faulted in Update on ")]
fn an_undeclared_reach_faults_as_it_does_in_a_game() {
    let (mut harness, node) = declared();
    harness.insert_resource(Score(3));
    harness.attach(node, Peeker::default());
    harness.update();
}

#[test]
fn the_same_reach_passes_before_the_first_frame() {
    let (mut harness, node) = declared();
    harness.insert_resource(Score(3));
    harness.attach(node, Peeker::default());
    let seen = harness.script::<Peeker, _>(node, |peeker, cx| {
        peeker.update(cx);
        peeker.seen
    });
    assert_eq!(seen, Some(3), "a test's own reach is not a script callback");
}

#[test]
#[should_panic(expected = "the declared access does not resolve")]
fn a_declaration_naming_a_component_the_test_never_added_fails_the_pass_after_its_attach() {
    let mut harness = ScriptHarness::from_registry(registry_of(&records()));
    let node = harness.spawn();
    harness.update();
    harness.attach(node, Mover);
    harness.update();
}

#[test]
fn a_declared_script_attached_later_runs_declared_from_its_first_pass() {
    let mut harness = ScriptHarness::from_registry(registry_of(&records()));
    let node = harness.spawn();
    harness.update();
    harness.add_component(node, Position(0.0));
    harness.insert_resource(Score(3));
    harness.attach(node, Mover);
    harness.update();
    let peeker = harness.spawn();
    harness.attach(peeker, Peeker::default());
    let fault = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| harness.update()));
    assert!(
        fault.is_err(),
        "Peeker reads the undeclared Score from its first pass on"
    );
    assert_eq!(harness.ctx(node, |cx| cx.get::<Position>().unwrap().0), 2.0);
}
