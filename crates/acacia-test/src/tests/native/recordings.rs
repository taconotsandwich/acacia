use acacia_ecs::FixedTimestep;
use acacia_script_host::access::ResourceAccessRegistry;
use acacia_script_rs::script::Time;
use acacia_script_time::time::TimeSnapshot;

use super::*;
use crate::{InputRecording, RecordedInput};
use crate::{TestCommand, TestStatus, acacia_test};
use acacia_ecs::{Entity, World};
use acacia_script_host::{
    registry::NativeScriptRegistry, runners::run_native_fixed_update, runners::run_native_update,
};
use std::{collections::BTreeMap, sync::Arc};

#[acacia_test]
#[derive(Default)]
struct ReplayFromFixed {
    state: u8,
}

impl ScriptTest for ReplayFromFixed {
    fn resume(&mut self, _cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        self.state += 1;
        match self.state {
            1 => Ok(TestStep::WaitFixedTicks(1)),
            2 => {
                Expect::equal(TestPhase::FixedUpdate, test.phase())?;
                let recording = InputRecording {
                    frame_delta: 0.02,
                    fixed_delta: 0.02,
                    duration_frames: 2,
                    commands: vec![
                        RecordedInput {
                            frame: 0,
                            command: TestCommand::Press {
                                window: 0,
                                key: "Space".into(),
                            },
                        },
                        RecordedInput {
                            frame: 1,
                            command: TestCommand::ReleaseAll,
                        },
                    ],
                };
                test.input.replay(&recording)
            }
            _ => {
                Expect::equal(4, test.frame())?;
                Ok(TestStep::Complete)
            }
        }
    }

    fn after_each(&mut self, _cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<(), TestFailure> {
        test.input.release_all();
        Ok(())
    }
}

fn replay_world() -> (World, Arc<NativeScriptRegistry>, Entity) {
    let id = discover()
        .unwrap()
        .into_iter()
        .find(|case| case.name == "ReplayFromFixed")
        .unwrap()
        .id;
    let (world, registry, driver) = execution::setup_configured(&id, |world, registry| {
        let mut resources = ResourceAccessRegistry::new();
        resources.register::<Time>();
        resources.register::<FixedTimestep>();
        registry.set_resource_access(resources);
        world.insert_resource(
            TimeSnapshot {
                delta_time: 0.02,
                fixed_delta_time: 0.02,
                ..Default::default()
            }
            .to_time(),
        );
        world.insert_resource(FixedTimestep::with_fixed_delta(0.02));
    });
    (world, registry, driver)
}

fn set_frame(world: &mut World, frame: u64) {
    let mut snapshot = TimeSnapshot::from_time(&world.resource::<Time>());
    snapshot.frame_count = frame;
    world.insert_resource(snapshot.to_time());
}

fn update(world: &mut World, registry: &NativeScriptRegistry, frame: u64) {
    set_frame(world, frame);
    run_native_update(world, registry);
}

#[test]
fn replay_from_fixed_waits_until_the_absolute_final_application_frame() {
    let (mut world, registry, _) = replay_world();
    update(&mut world, &registry, 1);
    set_frame(&mut world, 2);
    world.resource_mut::<FixedTimestep>().tick_count = 1;
    run_native_fixed_update(&mut world, &registry);
    assert_eq!(
        drain_commands(),
        [TestCommand::Press {
            window: 0,
            key: "Space".into()
        }]
    );
    update(&mut world, &registry, 2);
    assert!(drain_commands().is_empty());
    update(&mut world, &registry, 3);
    assert_eq!(snapshot().unwrap().status, TestStatus::Running);
    assert_eq!(drain_commands(), [TestCommand::ReleaseAll]);
    update(&mut world, &registry, 4);
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
    clear().unwrap();
}

#[test]
fn cancellation_clears_replay_before_the_next_offset_is_pumped() {
    let (mut world, registry, _) = replay_world();
    update(&mut world, &registry, 1);
    set_frame(&mut world, 2);
    world.resource_mut::<FixedTimestep>().tick_count = 1;
    run_native_fixed_update(&mut world, &registry);
    drain_commands();
    cancel();
    update(&mut world, &registry, 3);
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Canceled, "{:?}", result.failures);
    assert_eq!(drain_commands(), [TestCommand::ReleaseAll]);
    update(&mut world, &registry, 4);
    assert!(drain_commands().is_empty());
    clear().unwrap();
}

#[test]
fn replay_rejects_backward_clock_without_injecting_later_commands() {
    let (mut world, registry, _) = replay_world();
    update(&mut world, &registry, 1);
    set_frame(&mut world, 2);
    world.resource_mut::<FixedTimestep>().tick_count = 1;
    run_native_fixed_update(&mut world, &registry);
    drain_commands();
    update(&mut world, &registry, 1);
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Failed, "{:?}", result.failures);
    assert_eq!(result.failures.len(), 1, "{:?}", result.failures);
    assert_eq!(drain_commands(), [TestCommand::ReleaseAll]);
    clear().unwrap();
}

#[test]
fn recording_preserves_offsets_and_rejects_mismatch_without_input() {
    let mut context = TestContext::new(BTreeMap::new());
    context.input.sync_clock(10, Some((0.02, 0.03)));
    context.input.begin_record().unwrap();
    context.input.press("Space");
    context.input.sync_clock(11, Some((0.02, 0.03)));
    context.input.release_all();
    let recording = context.input.end_record().unwrap();
    assert_eq!(recording.duration_frames, 2);
    assert_eq!(
        recording.commands.iter().map(|entry| entry.frame).collect::<Vec<_>>(),
        [0, 1]
    );
    context.drain_commands();
    context.input.sync_clock(12, Some((0.02, 0.04)));
    assert!(context.input.replay(&recording).is_err());
    assert!(context.drain_commands().is_empty());
    context.input.sync_clock(12, Some((0.02, 0.03)));
    context.input.begin_record().unwrap();
    assert!(context.input.replay(&recording).is_err());
    assert!(context.input.finish(false).is_err());
}
