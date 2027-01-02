//! `ScriptHarness` driven through its own API over records that carry the
//! crate's real thunks: attach, the frame passes, the application signals,
//! teardown, and the two ways a test reaches the world.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use acacia_ecs::{Component, ComponentClone, Entity, Resource};

use super::ScriptHarness;
use crate::callbacks::{
    Awake, FixedUpdate, LateUpdate, OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit,
    OnApplicationResumed, OnApplicationSuspended, OnDestroy, OnDisable, OnEnable, OnLowMemory, Start, Update,
};
use crate::ctx::{ReparentMode, ScriptCtx};
use crate::export::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::field_access::{CaptureScriptFields, ScriptFieldValues};
use crate::test_support::{record, registry_of};
use acacia_app::engine::TimeState;
use acacia_app::{App, Time};

mod bound;
mod declared;
mod faults;

/// Implement `Component` the way `#[script]` does, under `harness_game::<Type>`.
macro_rules! script_component {
    ($ty:ident) => {
        impl ::acacia_ecs::Component for $ty {
            const ENABLEABLE: bool = true;
            const CLONE: ::acacia_ecs::ComponentClone<Self> = ::acacia_ecs::ComponentClone::copy();

            fn name() -> &'static str {
                concat!("harness_game::", stringify!($ty))
            }
        }
    };
}

pub(super) use script_component;

/// What the scripts did, in order: each entry names the callback.
#[derive(Default)]
struct Journal(Vec<&'static str>);

impl Resource for Journal {}

/// A resource a script reads by name.
struct Score(i32);

impl Resource for Score {}

/// A component a script and a test both reach by name.
struct Position(f32);

impl Component for Position {
    const CLONE: ComponentClone<Self> = ComponentClone::never();

    fn name() -> &'static str {
        "Position"
    }
}

fn note(cx: &mut ScriptCtx, entry: &'static str) {
    if let Some(mut journal) = cx.resource_mut::<Journal>() {
        journal.0.push(entry);
    }
}

/// Every callback, each noted in the `Journal`. `speed` is its one
/// `#[field]`; the rest is runtime state.
#[derive(Default, Clone)]
struct Pulse {
    speed: f32,
    boot: u32,
    deltas: Vec<f32>,
    score: Option<i32>,
}

script_component!(Pulse);

impl DeserializeFields for Pulse {
    fn acacia_deserialize_fields(&mut self, fields: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
        if let Some(speed) = <f32 as FieldValue>::read_authored(fields, "speed")? {
            self.speed = speed;
        }
        Ok(())
    }
}

impl CaptureScriptFields for Pulse {
    fn acacia_capture_fields(&self) -> ScriptFieldValues {
        vec![(String::from("speed"), self.speed.to_authored())]
    }
}

impl Awake for Pulse {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        note(cx, "Awake");
    }
}

impl OnEnable for Pulse {
    fn on_enable(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnEnable");
    }
}

impl Start for Pulse {
    fn start(&mut self, cx: &mut ScriptCtx) {
        note(cx, "Start");
    }
}

impl Update for Pulse {
    fn update(&mut self, cx: &mut ScriptCtx) {
        note(cx, "Update");
        self.deltas.push(cx.delta_time());
        self.score = cx.resource::<Score>().map(|score| score.0);
        if let Some(position) = cx.get_mut::<Position>() {
            position.0 += self.speed;
        }
    }
}

impl FixedUpdate for Pulse {
    fn fixed_update(&mut self, cx: &mut ScriptCtx) {
        note(cx, "FixedUpdate");
    }
}

impl LateUpdate for Pulse {
    fn late_update(&mut self, cx: &mut ScriptCtx) {
        note(cx, "LateUpdate");
    }
}

impl OnDisable for Pulse {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnDisable");
    }
}

impl OnDestroy for Pulse {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnDestroy");
    }
}

impl OnApplicationQuit for Pulse {
    fn on_application_quit(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnApplicationQuit");
    }
}

impl OnApplicationFocusGained for Pulse {
    fn on_application_focus_gained(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnApplicationFocusGained");
    }
}

impl OnApplicationFocusLost for Pulse {
    fn on_application_focus_lost(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnApplicationFocusLost");
    }
}

impl OnApplicationSuspended for Pulse {
    fn on_application_suspended(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnApplicationSuspended");
    }
}

impl OnApplicationResumed for Pulse {
    fn on_application_resumed(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnApplicationResumed");
    }
}

impl OnLowMemory for Pulse {
    fn on_low_memory(&mut self, cx: &mut ScriptCtx) {
        note(cx, "OnLowMemory");
    }
}

/// A harness running `Pulse` and the fault fixtures.
pub(super) fn harness() -> ScriptHarness {
    ScriptHarness::from_registry(registry_of(&[
        record!(Pulse, Pulse::name()),
        record!(faults::Faulty, faults::Faulty::name()),
    ]))
}

/// A harness with a `Journal` and one node carrying a `Pulse` of `speed`.
fn pulse(speed: f32) -> (ScriptHarness, Entity) {
    let mut harness = harness();
    harness.insert_resource(Journal::default());
    let node = harness.spawn();
    harness.attach(
        node,
        Pulse {
            speed,
            boot: 9,
            ..Pulse::default()
        },
    );
    (harness, node)
}

/// The journal so far, emptied.
fn drain(harness: &mut ScriptHarness, node: Entity) -> Vec<&'static str> {
    harness.ctx(node, |cx| core::mem::take(&mut cx.resource_mut::<Journal>().unwrap().0))
}

#[test]
fn attach_builds_the_instance_from_its_fields_and_fires_awake_then_on_enable() {
    let (mut harness, node) = pulse(2.5);
    assert_eq!(drain(&mut harness, node), ["Awake", "OnEnable"]);
    let (speed, boot) = harness.script::<Pulse, _>(node, |pulse, _| (pulse.speed, pulse.boot));
    assert_eq!(speed, 2.5, "a #[field] carries over");
    assert_eq!(boot, 0, "runtime state starts from Default");
}

#[test]
fn update_starts_once_then_updates_on_an_advancing_clock() {
    let (mut harness, node) = pulse(1.0);
    drain(&mut harness, node);
    harness.update();
    harness.update();
    assert_eq!(drain(&mut harness, node), ["Start", "Update", "Update"]);
    let frame = 1.0 / 60.0;
    let deltas = harness.script::<Pulse, _>(node, |pulse, _| pulse.deltas.clone());
    assert_eq!(deltas, [frame, frame]);
    let time = harness.ctx(node, |cx| {
        let time = cx.resource::<Time>().unwrap();
        (
            time.frame_count(),
            time.elapsed_time(),
            time.unscaled_elapsed_time(),
            time.fixed_tick_count(),
        )
    });
    assert_eq!(time.0, 2);
    assert_eq!(time.1, 2.0 * f64::from(frame));
    assert_eq!(time.2, 2.0 * f64::from(frame));
    assert_eq!(time.3, 0);
}

#[test]
fn a_written_clock_sets_the_next_frames() {
    let (mut harness, node) = pulse(1.0);
    harness.ctx(node, |cx| {
        let mut time = cx.resource_mut::<Time>().unwrap();
        let state = TimeState::of_mut(&mut time);
        state.set_delta_secs(0.5);
        state.set_unscaled_delta_secs(0.25);
        state.set_fixed_delta_secs(0.125);
    });
    harness.update();
    harness.fixed_update();
    harness.fixed_update();
    let seen = harness.ctx(node, |cx| {
        (
            cx.delta_time(),
            cx.fixed_delta_time(),
            cx.elapsed_time(),
            cx.unscaled_delta_time(),
            cx.unscaled_elapsed_time(),
        )
    });
    assert_eq!(seen, (0.5, 0.125, 0.5, 0.25, 0.25));
    let (fixed_tick_count, fixed_elapsed) = harness.ctx(node, |cx| {
        let time = cx.resource::<Time>().unwrap();
        (time.fixed_tick_count(), time.fixed_elapsed_time())
    });
    assert_eq!(fixed_tick_count, 2);
    assert_eq!(fixed_elapsed, 0.25);
    assert_eq!(harness.script::<Pulse, _>(node, |pulse, _| pulse.deltas.clone()), [0.5]);
}

#[test]
fn fixed_and_late_updates_wait_for_start() {
    let (mut harness, node) = pulse(1.0);
    drain(&mut harness, node);
    harness.fixed_update();
    harness.late_update();
    assert!(drain(&mut harness, node).is_empty(), "nothing has started yet");
    harness.update();
    harness.late_update();
    harness.fixed_update();
    assert_eq!(
        drain(&mut harness, node),
        ["Start", "Update", "LateUpdate", "FixedUpdate"]
    );
}

#[test]
fn application_signals_reach_started_scripts() {
    let (mut harness, node) = pulse(1.0);
    harness.on_application_focus_lost();
    drain(&mut harness, node);
    harness.update();
    harness.on_application_focus_lost();
    harness.on_application_suspended();
    harness.on_low_memory();
    harness.on_application_resumed();
    harness.on_application_focus_gained();
    harness.on_application_quit();
    assert_eq!(
        drain(&mut harness, node),
        [
            "Start",
            "Update",
            "OnApplicationFocusLost",
            "OnApplicationSuspended",
            "OnLowMemory",
            "OnApplicationResumed",
            "OnApplicationFocusGained",
            "OnApplicationQuit"
        ]
    );
}

#[test]
fn destroy_tears_the_subtree_down() {
    let (mut harness, parent) = pulse(1.0);
    let child = harness.spawn();
    harness.attach(child, Pulse::default());
    harness.ctx(parent, |cx| {
        cx.reparent(child, Some(parent), ReparentMode::KeepLocalPose)
    });
    assert_eq!(harness.ctx(parent, |cx| cx.parent(child)), Some(parent));
    drain(&mut harness, parent);
    let keeper = harness.spawn();
    harness.destroy(parent);
    assert_eq!(
        drain(&mut harness, keeper),
        ["OnDisable", "OnDestroy", "OnDisable", "OnDestroy"]
    );
    assert!(!harness.ctx(keeper, |cx| cx.is_alive(parent) || cx.is_alive(child)));
}

#[test]
fn ctx_reads_and_writes_components_and_resources_by_name() {
    let (mut harness, node) = pulse(0.5);
    harness.add_component(node, Position(1.0));
    harness.insert_resource(Score(3));
    harness.update();
    let (position, score) = harness.ctx(node, |cx| {
        let position = cx.get::<Position>().unwrap().0;
        cx.resource_mut::<Score>().unwrap().0 = 4;
        (position, harness_score(cx))
    });
    assert_eq!(position, 1.5, "the script moved it");
    assert_eq!(score, 4);
    assert_eq!(harness.script::<Pulse, _>(node, |pulse, _| pulse.score), Some(3));
    harness.update();
    assert_eq!(harness.script::<Pulse, _>(node, |pulse, _| pulse.score), Some(4));
}

fn harness_score(cx: &ScriptCtx) -> i32 {
    cx.resource::<Score>().unwrap().0
}

#[test]
fn a_resource_is_hidden_from_scripts_until_the_harness_inserts_it() {
    let (mut harness, node) = pulse(1.0);
    harness.update();
    assert_eq!(harness.script::<Pulse, _>(node, |pulse, _| pulse.score), None);
    harness.insert_resource(Score(7));
    harness.update();
    assert_eq!(harness.script::<Pulse, _>(node, |pulse, _| pulse.score), Some(7));
}

#[test]
fn ctx_applies_its_commands_at_its_flush() {
    let (mut harness, node) = pulse(1.0);
    let keeper = harness.spawn();
    drain(&mut harness, node);
    harness.ctx(keeper, |cx| {
        cx.destroy(node);
        assert!(cx.is_alive(node), "a command waits for the flush");
    });
    assert_eq!(drain(&mut harness, keeper), ["OnDisable", "OnDestroy"]);
    assert!(!harness.ctx(keeper, |cx| cx.is_alive(node)));
}

#[test]
fn a_node_toggle_settles_its_scripts_where_it_lands() {
    let (mut harness, node) = pulse(1.0);
    drain(&mut harness, node);
    harness.ctx(node, |cx| cx.set_enabled(node, false));
    assert_eq!(drain(&mut harness, node), ["OnDisable"]);
    harness.ctx(node, |cx| cx.set_enabled(node, true));
    assert_eq!(drain(&mut harness, node), ["OnEnable"]);
}

#[test]
fn script_reaches_the_instance_and_its_own_enable_toggle() {
    let (mut harness, node) = pulse(1.0);
    drain(&mut harness, node);
    harness.script::<Pulse, _>(node, |pulse, cx| {
        pulse.speed = 4.0;
        cx.set_script_enabled(false);
    });
    assert_eq!(drain(&mut harness, node), ["OnDisable"]);
    harness.update();
    assert!(drain(&mut harness, node).is_empty(), "a disabled script does not start");
    let (speed, enabled) = harness.script::<Pulse, _>(node, |pulse, cx| (pulse.speed, cx.is_script_enabled()));
    assert_eq!(speed, 4.0);
    assert!(!enabled);
}

#[test]
fn a_component_is_registered_under_its_name_once() {
    let mut harness = harness();
    let first = harness.spawn();
    let second = harness.spawn();
    harness.add_component(first, Position(1.0));
    harness.add_component(second, Position(2.0));
    harness.add_component(second, Position(3.0));
    let read = |harness: &mut ScriptHarness, node| harness.ctx(node, |cx| cx.get::<Position>().unwrap().0);
    assert_eq!(read(&mut harness, first), 1.0);
    assert_eq!(read(&mut harness, second), 3.0);
}

#[test]
fn new_registers_what_is_linked_into_the_binary() {
    assert!(
        !crate::registry::NativeScriptRegistry::has_linked_records(),
        "this binary links no #[script]"
    );
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.update();
    assert!(harness.ctx(node, |cx| cx.is_alive(node)));
    let mut harness = ScriptHarness::default();
    let node = harness.spawn();
    assert!(harness.ctx(node, |cx| cx.resource::<Time>().is_some()));
}

#[test]
fn from_app_runs_over_the_world_the_apps_plugins_built() {
    let mut app = App::new();
    app.world.register_component::<Position>(Position::name());
    let node = app.world.spawn();
    app.world.add_component(node, Position(4.0));

    let mut harness = ScriptHarness::from_app(app);
    harness.update();

    assert_eq!(
        harness.ctx(node, |cx| cx.get::<Position>().map(|position| position.0)),
        Some(4.0)
    );
    assert!(harness.ctx(node, |cx| cx.resource::<Time>().is_some()));
}

#[test]
#[should_panic(expected = "`harness_game::Pulse` is a script: attach it instead")]
fn add_component_refuses_a_script() {
    let mut harness = harness();
    let node = harness.spawn();
    harness.add_component(node, Pulse::default());
}

#[test]
#[should_panic(expected = "`harness_game::Pulse` is not a script linked into this binary")]
fn attach_refuses_a_script_the_registry_lacks() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.attach(node, Pulse::default());
}

#[test]
#[should_panic(expected = "`harness_game::Pulse` is not a script linked into this binary")]
fn script_refuses_a_script_the_registry_lacks() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.script::<Pulse, _>(node, |_, _| ());
}

#[test]
#[should_panic(expected = "has no `harness_game::Pulse`")]
fn script_needs_the_instance_on_the_node() {
    let mut harness = harness();
    let node = harness.spawn();
    harness.script::<Pulse, _>(node, |_, _| ());
}
