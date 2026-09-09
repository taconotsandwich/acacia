use super::*;
use acacia_ecs::{FixedTimestep, Name, World};
use acacia_script_rs::{
    run_native_fixed_update, run_native_update, ResourceAccessRegistry, TimeResource,
};

struct WaitingCase {
    step: u8,
    count: u64,
}
impl ScriptTest for WaitingCase {
    fn resume(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        let entity = cx.entity();
        self.step += 1;
        match self.step {
            1 => {
                cx.get_on_mut::<Name>(entity).unwrap().0 = "waiting".into();
                Ok(TestStep::WaitFrames(self.count))
            }
            2 => {
                assert_eq!(test.phase(), TestPhase::Update);
                assert_eq!(
                    cx.get_on::<Name>(entity).unwrap().0,
                    "changed between callbacks"
                );
                cx.get_on_mut::<Name>(entity).unwrap().0 = "fixed wait".into();
                Ok(TestStep::WaitFixedTicks(2))
            }
            _ => {
                assert_eq!(test.phase(), TestPhase::FixedUpdate);
                assert_eq!(
                    cx.get_on::<Name>(entity).unwrap().0,
                    "changed during fixed wait"
                );
                Ok(TestStep::Complete)
            }
        }
    }
}

fn waiting(id: &str, count: u64) -> TestRegistration {
    let mut descriptor = registration().descriptor;
    descriptor.id = id.into();
    let create: fn() -> Box<dyn ScriptTest> = match count {
        0 => || Box::new(WaitingCase { step: 0, count: 0 }),
        u64::MAX => || {
            Box::new(WaitingCase {
                step: 0,
                count: u64::MAX,
            })
        },
        _ => || Box::new(WaitingCase { step: 0, count: 2 }),
    };
    TestRegistration { descriptor, create }
}
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static WAIT: fn() -> TestRegistration = || waiting("wait::normal", 2);
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static ZERO: fn() -> TestRegistration = || waiting("wait::zero", 0);
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static OVERFLOW: fn() -> TestRegistration = || waiting("wait::overflow", u64::MAX);

fn clocks(world: &mut World, frame: u64, fixed_tick: u64) {
    world.resource_mut::<TimeResource>().frame_count = frame;
    world.resource_mut::<FixedTimestep>().tick_count = fixed_tick;
}

#[test]
fn waits_resume_only_in_the_requested_live_phase_with_a_fresh_world_borrow() {
    let (mut world, registry, entity) =
        execution::setup_configured("wait::normal", |world, registry| {
            let mut resources = ResourceAccessRegistry::new();
            resources.register::<TimeResource>();
            resources.register::<FixedTimestep>();
            registry.set_resource_access(resources);
            world.insert_resource(TimeResource::default());
            world.insert_resource(FixedTimestep::with_fixed_delta(0.02));
        });
    clocks(&mut world, 10, 20);
    run_native_fixed_update(&mut world, &registry);
    assert_eq!(world.get_component::<Name>(entity).unwrap().0, "before");
    run_native_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().frames, 10);
    world.get_component_mut::<Name>(entity).unwrap().0 = "changed between callbacks".into();
    clocks(&mut world, 11, 25);
    run_native_update(&mut world, &registry);
    run_native_fixed_update(&mut world, &registry);
    assert_eq!(
        world.get_component::<Name>(entity).unwrap().0,
        "changed between callbacks"
    );
    clocks(&mut world, 12, 25);
    run_native_update(&mut world, &registry);
    assert_eq!(world.get_component::<Name>(entity).unwrap().0, "fixed wait");
    world.get_component_mut::<Name>(entity).unwrap().0 = "changed during fixed wait".into();
    clocks(&mut world, 13, 26);
    run_native_update(&mut world, &registry);
    run_native_fixed_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Running);
    clocks(&mut world, 13, 27);
    run_native_update(&mut world, &registry);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Running);
    run_native_fixed_update(&mut world, &registry);
    let result = snapshot().unwrap();
    assert_eq!(result.status, crate::TestStatus::Passed, "{result:?}");
    assert_eq!((result.frames, result.fixed_ticks), (13, 27));
    world.despawn(entity);
    clear().unwrap();
}

#[test]
fn invalid_waits_and_effective_frame_budget_fail_without_resuming_the_body() {
    for (id, message) in [
        ("wait::zero", "greater than zero"),
        ("wait::overflow", "overflow"),
    ] {
        let (mut world, registry, entity) = execution::setup(id);
        run_native_update(&mut world, &registry);
        let result = snapshot().unwrap();
        assert_eq!(result.status, crate::TestStatus::Failed);
        assert!(result.failures[0].message.contains(message));
        world.despawn(entity);
        clear().unwrap();
    }
    let (mut world, registry, entity) = execution::setup("wait::normal");
    clear().unwrap();
    begin(
        "wait::normal",
        Default::default(),
        TestOptions {
            max_frames: 1,
            ..TestOptions::default()
        },
    )
    .unwrap();
    run_native_update(&mut world, &registry);
    assert!(clear().is_err(), "live waits require scoped destruction");
    run_native_update(&mut world, &registry);
    let result = snapshot().unwrap();
    assert_eq!(result.failures[0].kind, FailureKind::Timeout);
    assert_eq!(result.failures[0].frame, Some(2));
    assert_eq!(world.get_component::<Name>(entity).unwrap().0, "waiting");
    world.despawn(entity);
    clear().unwrap();
}
