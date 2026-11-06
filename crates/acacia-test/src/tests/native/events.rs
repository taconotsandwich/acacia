use std::cell::RefCell;

use acacia_ecs::Event;
use acacia_script_rs::EventAccessRegistry;

use super::*;
use crate::{TestCommand, TestStatus, acacia_test};
use acacia_ecs::{Entity, World};
use acacia_script_rs::{NativeScriptRegistry, run_native_fixed_update, run_native_update};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
struct Delivered(u32);
impl Event for Delivered {}

thread_local! {
    static RETAINED: RefCell<Option<EventProbe<Delivered>>> = const { RefCell::new(None) };
}

#[acacia_test]
#[derive(Default)]
struct EventCase {
    probe: Option<EventProbe<Delivered>>,
}

impl ScriptTest for EventCase {
    fn before_each(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        let probe = test.watch_events(cx);
        probe.expect_values(&[Delivered(1)])?;
        RETAINED.with(|retained| *retained.borrow_mut() = Some(probe.clone()));
        self.probe = Some(probe);
        Ok(())
    }

    fn resume(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        let probe = self.probe.as_ref().unwrap();
        if test.frame() == 1 {
            return Ok(TestStep::WaitFrames(3));
        }
        probe.expect_values(&[Delivered(1), Delivered(2), Delivered(3), Delivered(4)])?;
        Expect::equal(&[Delivered(4)][..], &cx.events::<Delivered>()[..])?;
        for (index, entry) in probe.entries().iter().enumerate() {
            Expect::equal(index as u64 + 1, entry.frame)?;
        }
        Ok(TestStep::Complete)
    }

    fn after_each(
        &mut self,
        _cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        test.observe("events_in_teardown", self.probe.as_ref().unwrap().count())
    }
}

fn event_world() -> (World, Arc<NativeScriptRegistry>, Entity) {
    let id = discover()
        .unwrap()
        .into_iter()
        .find(|case| case.name == "EventCase")
        .unwrap()
        .id;
    let (world, registry, driver) = execution::setup_configured(&id, |world, registry| {
        let mut events = EventAccessRegistry::new();
        events.register::<Delivered>();
        registry.set_event_access(events);
        world.register_event::<Delivered>();
    });
    (world, registry, driver)
}

fn advance(world: &mut World, registry: &NativeScriptRegistry, value: u32) {
    world.send_event(Delivered(value));
    world.swap_events();
    assert_eq!(run_native_update(world, registry).panicked, 0);
}

#[test]
fn event_probe_captures_batches_during_waits_without_consuming_them() {
    let (mut world, registry, _) = event_world();
    for frame in 1..=4 {
        advance(&mut world, &registry, frame);
        run_native_fixed_update(&mut world, &registry);
    }
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
    RETAINED.with(|retained| assert_eq!(retained.borrow().as_ref().unwrap().count(), 4));
    advance(&mut world, &registry, 5);
    RETAINED.with(|retained| assert_eq!(retained.borrow_mut().take().unwrap().count(), 4));
    clear().unwrap();
}

#[test]
fn cancellation_captures_the_final_batch_and_releases_case_capture() {
    let (mut world, registry, _) = event_world();
    advance(&mut world, &registry, 1);
    cancel();
    advance(&mut world, &registry, 2);
    assert_eq!(snapshot().unwrap().status, TestStatus::Canceled);
    assert!(
        matches!(drain_commands().as_slice(), [TestCommand::Observe { name, value }]
        if name == "events_in_teardown" && value == 2)
    );
    clear().unwrap();
    advance(&mut world, &registry, 3);
    RETAINED.with(|retained| {
        retained
            .borrow_mut()
            .take()
            .unwrap()
            .expect_count(2)
            .unwrap()
    });
}
