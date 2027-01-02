use crate::behavior::*;
use crate::{access::ResourceAccessRegistry, ctx::ScriptCtx, registry::NativeScriptRegistry};
use crate::{
    export::EMPTY_FIELDS, export::access_list, export::behavior_thunk, export::deserialize_thunk, export::make_record,
};
use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_ecs::{Component, ComponentTypeId, Entity, FrameExecution, Schedule, World, WorldAccess};
use alloc::sync::Arc;

mod barriers;
mod concurrency;
mod lifecycle;

#[derive(Clone, Default)]
enum Mode {
    #[default]
    Complete,
    Timer(f32),
    Phases,
    Busy,
    Panic(Entity),
    Destroy(Entity),
    Disable,
    Instantiate(Entity),
    Missing(Entity),
    RawInstantiate(Entity),
    Cancel(BehaviorHandle),
    Violate,
    Duplicate,
    Branch,
    Parallel(Arc<concurrency::Probe>),
    Trace(Arc<std::sync::Mutex<Vec<&'static str>>>, &'static str),
    UntilReady {
        target: Entity,
    },
    UntilAlreadyTrue,
    DuringAlive {
        target: Entity,
    },
    DuringAlreadyFalse,
    PredicatePanic,
    PredicateWrongType,
    #[cfg(feature = "assets")]
    AssetReady(Box<crate::ctx::AssetHandle<acacia_loader::Text>>),
}
#[derive(Clone, Default)]
struct State {
    mode: Mode,
    step: u32,
    value: u32,
    result: Option<Entity>,
}
impl State {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, input: BehaviorInput) -> BehaviorStep {
        let step = self.step;
        self.step += 1;
        match self.mode.clone() {
            Mode::Complete => {
                self.value += 1;
                BehaviorStep::COMPLETE
            }
            Mode::Timer(seconds) => {
                if step == 0 {
                    BehaviorStep::seconds(seconds)
                } else {
                    self.value += 1;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::Phases => match step {
                0 | 1 => BehaviorStep::next_fixed_update(),
                2 | 3 => BehaviorStep::end_of_frame(),
                4 => BehaviorStep::next_frame(),
                _ => BehaviorStep::COMPLETE,
            },
            Mode::Busy => BehaviorStep::CONTINUE,
            Mode::Panic(target) => {
                cx.destroy(target);
                panic!("behavior failed");
            }
            Mode::Destroy(target) => {
                if step == 0 {
                    cx.destroy(target);
                    BehaviorStep::CONTINUE
                } else {
                    assert!(!cx.is_alive(target));
                    self.value += 1;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::Disable => {
                if step == 0 {
                    cx.set_script_enabled(false);
                    BehaviorStep::CONTINUE
                } else {
                    self.value += 1;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::Instantiate(target) => {
                if step == 0 {
                    BehaviorStep::instantiate(target)
                } else {
                    let entity = input.instantiated().expect("barrier result").unwrap();
                    assert!(cx.is_alive(entity));
                    self.result = Some(entity);
                    BehaviorStep::COMPLETE
                }
            }
            Mode::Missing(target) => {
                if step == 0 {
                    BehaviorStep::instantiate(target)
                } else {
                    assert!(input.instantiated().unwrap().is_err());
                    BehaviorStep::COMPLETE
                }
            }
            Mode::RawInstantiate(target) => {
                cx.instantiate(target).unwrap();
                BehaviorStep::COMPLETE
            }
            Mode::Cancel(handle) => {
                handle.cancel();
                BehaviorStep::COMPLETE
            }
            Mode::Violate => {
                let _ = cx.get::<Secret>();
                BehaviorStep::COMPLETE
            }
            Mode::Duplicate => {
                cx.start_behavior();
                BehaviorStep::COMPLETE
            }
            Mode::Branch => {
                if step == 6 {
                    return BehaviorStep::COMPLETE;
                }
                if step.is_multiple_of(2) {
                    self.value += step;
                    BehaviorStep::seconds(0.0)
                } else {
                    BehaviorStep::next_frame()
                }
            }
            Mode::Parallel(probe) => {
                probe.run(cx);
                self.value += 1;
                BehaviorStep::COMPLETE
            }
            Mode::Trace(log, label) => {
                log.lock().unwrap().push(label);
                BehaviorStep::COMPLETE
            }
            Mode::UntilReady { target } => {
                if step == 0 {
                    BehaviorStep::until(move |this: &Left, cx| this.0.value >= 2 && !cx.is_alive(target))
                } else {
                    self.value += 10;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::UntilAlreadyTrue => {
                if step == 0 {
                    self.value = 5;
                    BehaviorStep::until(|this: &Left, cx| this.0.value == 5 && cx.is_alive(cx.entity()))
                } else {
                    self.value += 1;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::DuringAlive { target } => {
                if step == 0 {
                    BehaviorStep::during(move |this: &Left, cx| this.0.value == 0 || cx.is_alive(target))
                } else {
                    self.value += 20;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::DuringAlreadyFalse => {
                if step == 0 {
                    BehaviorStep::during(|this: &Left, cx| this.0.value > 0 && cx.is_alive(cx.entity()))
                } else {
                    self.value += 1;
                    BehaviorStep::COMPLETE
                }
            }
            Mode::PredicatePanic => BehaviorStep::until(|_: &Left, _| panic!("predicate boom")),
            Mode::PredicateWrongType => BehaviorStep::until(|_: &Right, _| true),
            #[cfg(feature = "assets")]
            Mode::AssetReady(handle) => {
                if step == 0 {
                    handle.ready()
                } else {
                    self.value = handle.asset(|t| t.text().len() as u32).unwrap_or(0);
                    BehaviorStep::COMPLETE
                }
            }
        }
    }
}
#[derive(Clone, Default)]
struct Left(State);
impl Component for Left {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "behavior_tests::Left"
    }
}
impl Behavior for Left {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, input: BehaviorInput) -> BehaviorStep {
        self.0.resume(cx, input)
    }
}
#[derive(Clone, Default)]
struct Right(State);
impl Component for Right {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::copy();

    fn name() -> &'static str {
        "behavior_tests::Right"
    }
}
impl Behavior for Right {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, input: BehaviorInput) -> BehaviorStep {
        self.0.resume(cx, input)
    }
}
struct Secret;
impl Component for Secret {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "behavior_tests::Secret"
    }
}
#[derive(Default)]
struct Counter(u32);
impl acacia_ecs::Resource for Counter {}

struct Fixture {
    world: World,
    registry: Arc<NativeScriptRegistry>,
    schedule: Schedule,
    entities: [Entity; 2],
    columns: [ComponentTypeId; 2],
}
impl Fixture {
    fn new(declared: bool, conflict: bool) -> Self {
        static TIME: [&str; 1] = ["Time"];
        static COUNTER: [&str; 1] = ["Counter"];
        let access = [
            access_list(&[]),
            access_list(&[]),
            if declared { access_list(&TIME) } else { access_list(&[]) },
            if conflict {
                access_list(&COUNTER)
            } else {
                access_list(&[])
            },
            access_list(&[]),
        ];
        let mut records = [
            make_record::<Left>(
                Left::name(),
                deserialize_thunk::<Left>,
                [None; 14],
                access,
                EMPTY_FIELDS,
            ),
            make_record::<Right>(
                Right::name(),
                deserialize_thunk::<Right>,
                [None; 14],
                access,
                EMPTY_FIELDS,
            ),
        ];
        records[0].behavior = Some(behavior_thunk::<Left>);
        records[0].execution_order = -10;
        records[1].behavior = Some(behavior_thunk::<Right>);
        let mut registry = crate::test_support::registry_of(&records);
        let mut world = crate::test_support::world_with_columns(&mut registry);
        world.register_component::<Secret>(Secret::name());
        let mut time = acacia_app::engine::TimeState::new().into_time();
        TimeState::of_mut(&mut time).set_delta_secs(0.25);
        world.insert_resource(time);
        world.insert_resource(Counter::default());
        let mut resources = ResourceAccessRegistry::new();
        resources.register::<Time>();
        resources.register::<Counter>();
        registry.set_resource_access(resources);
        crate::access::resolve_script_access(&world, &mut registry).unwrap();
        let columns = [
            crate::test_support::cid_of(&registry, Left::name()),
            crate::test_support::cid_of(&registry, Right::name()),
        ];
        let entities = [world.spawn(), world.spawn()];
        world
            .add_boxed_component_by_id(entities[0], columns[0], Box::new(Left::default()))
            .unwrap();
        world
            .add_boxed_component_by_id(entities[1], columns[1], Box::new(Right::default()))
            .unwrap();
        for i in 0..2 {
            crate::lifecycle::states_mut(&mut world).seed_attached(entities[i], columns[i]);
        }
        let registry = Arc::new(registry);
        let mut schedule = Schedule::new();
        install_behavior_systems(&mut schedule, registry.clone());
        install_behavior_systems(&mut schedule, registry.clone());
        Self {
            world,
            registry,
            schedule,
            entities,
            columns,
        }
    }
    fn start(&mut self, i: usize, mode: Mode) -> BehaviorHandle {
        let cell = WorldAccess::from_shared(&self.world);
        let mut row = cell
            .component_row_mut_by_id_unasserted(self.entities[i], self.columns[i])
            .unwrap();
        let state = State {
            mode,
            ..Default::default()
        };
        if i == 0 {
            row.any_mut().unwrap().downcast_mut::<Left>().unwrap().0 = state;
        } else {
            row.any_mut().unwrap().downcast_mut::<Right>().unwrap().0 = state;
        }
        drop(row);
        self.world
            .get_component::<Behaviors>(self.entities[i])
            .unwrap()
            .start(self.columns[i])
    }
    fn state(&self, i: usize) -> State {
        if i == 0 {
            crate::test_support::script::<Left>(&self.world, self.entities[i], self.columns[i])
                .0
                .clone()
        } else {
            crate::test_support::script::<Right>(&self.world, self.entities[i], self.columns[i])
                .0
                .clone()
        }
    }
    fn tick(&mut self, frame: u64, phase: BehaviorPhase) -> BehaviorReport {
        TimeState::of_mut(&mut self.world.get_resource_mut::<Time>().unwrap()).set_frame_count(frame);
        pump_behaviors(&mut self.world, &self.registry, phase)
    }
}

#[test]
fn typed_state_advances_and_completes_on_both_access_paths() {
    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        let handle = f.start(0, Mode::Branch);
        for frame in 0..7 {
            assert!(f.tick(frame, BehaviorPhase::Update).failures.is_empty());
        }
        assert_eq!(handle.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 6);
    }
}
#[test]
fn sleeping_state_is_inspectable_and_not_resumed() {
    let mut f = Fixture::new(true, false);
    let handle = f.start(0, Mode::Timer(1.0));
    f.tick(0, BehaviorPhase::Update);
    for frame in 1..4 {
        assert_eq!(f.tick(frame, BehaviorPhase::Update).steps, 0);
    }
    let rows = f.world.get_component::<Behaviors>(f.entities[0]).unwrap().snapshots();
    assert_eq!(rows[0].wait, Some(WaitCondition::Seconds(0.25)));
    assert_eq!(f.state(0).step, 1);
    f.tick(4, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
}
#[test]
fn zero_seconds_and_phase_waits_preserve_boundaries() {
    let mut f = Fixture::new(true, false);
    let zero = f.start(0, Mode::Timer(0.0));
    f.tick(7, BehaviorPhase::FixedUpdate);
    f.tick(7, BehaviorPhase::Update);
    assert_eq!(zero.status(), BehaviorStatus::Running);
    f.tick(8, BehaviorPhase::Update);
    assert_eq!(zero.status(), BehaviorStatus::Completed);
    let handle = f.start(0, Mode::Phases);
    for (phase, frame, step) in [
        (BehaviorPhase::Update, 9, 1),
        (BehaviorPhase::FixedUpdate, 9, 2),
        (BehaviorPhase::FixedUpdate, 9, 3),
        (BehaviorPhase::EndOfFrame, 9, 4),
        (BehaviorPhase::Update, 10, 4),
        (BehaviorPhase::EndOfFrame, 10, 5),
        (BehaviorPhase::Update, 10, 5),
        (BehaviorPhase::Update, 11, 6),
    ] {
        f.tick(frame, phase);
        assert_eq!(f.state(0).step, step);
    }
    assert_eq!(handle.status(), BehaviorStatus::Completed);
}
/// A frame that is not drawn has no `PostRender` phase, and still has an end.
#[test]
fn end_of_frame_waits_resume_in_drawn_and_undrawn_frames() {
    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        f.schedule.initialize(&mut f.world);
        let handle = f.start(0, Mode::Phases);
        for (frame, phase) in [(1, BehaviorPhase::Update), (1, BehaviorPhase::FixedUpdate)] {
            f.tick(frame, phase);
        }
        f.tick(1, BehaviorPhase::FixedUpdate);
        assert_eq!(f.state(0).step, 3, "the behavior waits for an end of frame");

        f.schedule.end_unrendered_frame(&mut f.world);
        assert_eq!(f.state(0).step, 4);
        f.schedule.run_frame(&mut f.world, FrameExecution::RenderOnly);
        assert_eq!(f.state(0).step, 5);
        assert_eq!(handle.status(), BehaviorStatus::Running);
    }
}
#[test]
fn failures_are_isolated_and_structural_commands_rollback() {
    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        let target = f.world.spawn();
        let bad = f.start(0, Mode::Panic(target));
        let good = f.start(1, Mode::Complete);
        assert_eq!(f.tick(0, BehaviorPhase::Update).failures.len(), 1);
        assert_eq!(bad.status(), BehaviorStatus::Faulted(BehaviorFault::Panicked));
        assert_eq!(good.status(), BehaviorStatus::Completed);
        assert!(f.world.is_alive(target));
    }
}
#[test]
fn undeclared_access_and_unbounded_steps_are_contained() {
    for (mode, fault) in [
        (Mode::Violate, BehaviorFault::Panicked),
        (Mode::Busy, BehaviorFault::StepBudgetExceeded),
        (Mode::Duplicate, BehaviorFault::Panicked),
        (Mode::Timer(f32::NAN), BehaviorFault::Panicked),
    ] {
        let mut f = Fixture::new(true, false);
        let bad = f.start(0, mode);
        let good = f.start(1, Mode::Complete);
        assert_eq!(f.tick(0, BehaviorPhase::Update).failures.len(), 1);
        assert_eq!(bad.status(), BehaviorStatus::Faulted(fault));
        assert_eq!(good.status(), BehaviorStatus::Completed);
    }
}
#[test]
fn declared_instantiation_delivers_a_live_result_after_the_barrier() {
    let mut f = Fixture::new(true, false);
    let prototype = f.world.spawn();
    let handle = f.start(0, Mode::Instantiate(prototype));
    f.tick(0, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Running);
    assert!(f.state(0).result.is_none());
    f.tick(0, BehaviorPhase::EndOfFrame);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
    assert!(f.world.is_alive(f.state(0).result.unwrap()));
}
#[test]
fn structural_continuations_wait_for_committed_effects() {
    let mut f = Fixture::new(true, false);
    let target = f.world.spawn();
    let handle = f.start(0, Mode::Destroy(target));
    f.tick(0, BehaviorPhase::Update);
    assert!(!f.world.is_alive(target));
    assert_eq!(f.state(0).step, 1);
    f.tick(0, BehaviorPhase::EndOfFrame);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
    let owner = f.entities[0];
    let handle = f.start(0, Mode::Destroy(owner));
    f.tick(1, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Cancelled);
}

#[test]
fn exclusive_behaviors_prepare_in_script_execution_order() {
    let mut f = Fixture::new(false, false);
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let right = f.start(1, Mode::Trace(log.clone(), "right"));
    let left = f.start(0, Mode::Trace(log.clone(), "left"));
    let report = f.tick(0, BehaviorPhase::Update);
    assert!(report.failures.is_empty());
    assert_eq!(report.completed, 2);
    assert_eq!(left.status(), BehaviorStatus::Completed);
    assert_eq!(right.status(), BehaviorStatus::Completed);
    assert_eq!(*log.lock().unwrap(), vec!["left", "right"]);
}

#[test]
fn until_waits_across_frames_reading_state_and_context_and_resumes_immediately_when_true() {
    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        let target = f.world.spawn();
        let handle = f.start(0, Mode::UntilReady { target });

        // Frame 0: runs step 0, predicate is false (value == 0, target alive) -> waits.
        let r0 = f.tick(0, BehaviorPhase::Update);
        assert!(r0.failures.is_empty());
        assert_eq!(r0.steps, 1);
        assert_eq!(handle.status(), BehaviorStatus::Running);
        let rows = f.world.get_component::<Behaviors>(f.entities[0]).unwrap().snapshots();
        assert!(matches!(rows[0].wait, Some(WaitCondition::Predicate(_))));

        // Frame 1: own state satisfied, but context target still alive -> still waits.
        let cell = WorldAccess::from_shared(&f.world);
        cell.component_row_mut_by_id_unasserted(f.entities[0], f.columns[0])
            .unwrap()
            .any_mut()
            .unwrap()
            .downcast_mut::<Left>()
            .unwrap()
            .0
            .value = 2;
        assert_eq!(f.tick(1, BehaviorPhase::Update).steps, 0);
        assert_eq!(handle.status(), BehaviorStatus::Running);

        // Non-Update phase does not advance predicate waits.
        f.world.despawn(target);
        assert_eq!(f.tick(1, BehaviorPhase::FixedUpdate).steps, 0);
        assert_eq!(handle.status(), BehaviorStatus::Running);

        // Frame 2: both state and context predicate satisfied -> resumes and completes.
        let r2 = f.tick(2, BehaviorPhase::Update);
        assert!(r2.failures.is_empty());
        assert_eq!(r2.steps, 1);
        assert_eq!(handle.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 12);

        // Predicate already true resumes immediately on the same frame.
        let immediate = f.start(0, Mode::UntilAlreadyTrue);
        let r3 = f.tick(3, BehaviorPhase::Update);
        assert!(r3.failures.is_empty());
        assert_eq!(r3.steps, 2);
        assert_eq!(immediate.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 6);
    }
}

#[test]
fn during_waits_while_true_and_resumes_when_false_or_immediately_if_already_false() {
    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        let target = f.world.spawn();
        let handle = f.start(0, Mode::DuringAlive { target });

        // Frame 0: predicate is already true (value == 0 || target alive) -> waits.
        let r0 = f.tick(0, BehaviorPhase::Update);
        assert!(r0.failures.is_empty());
        assert_eq!(r0.steps, 1);
        assert_eq!(handle.status(), BehaviorStatus::Running);

        // Frame 1: state value becomes 1, target still alive -> predicate still true -> waits.
        let cell = WorldAccess::from_shared(&f.world);
        cell.component_row_mut_by_id_unasserted(f.entities[0], f.columns[0])
            .unwrap()
            .any_mut()
            .unwrap()
            .downcast_mut::<Left>()
            .unwrap()
            .0
            .value = 1;
        assert_eq!(f.tick(1, BehaviorPhase::Update).steps, 0);
        assert_eq!(handle.status(), BehaviorStatus::Running);

        // Frame 2: target despawned -> predicate becomes false -> resumes and completes.
        f.world.despawn(target);
        let r2 = f.tick(2, BehaviorPhase::Update);
        assert!(r2.failures.is_empty());
        assert_eq!(r2.steps, 1);
        assert_eq!(handle.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 21);

        // Predicate already false resumes immediately on the same frame.
        let immediate = f.start(0, Mode::DuringAlreadyFalse);
        let r3 = f.tick(3, BehaviorPhase::Update);
        assert!(r3.failures.is_empty());
        assert_eq!(r3.steps, 2);
        assert_eq!(immediate.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 1);
    }
}

#[test]
fn predicate_faults_are_contained_and_typed_mismatches_report_invalid_wait() {
    for (mode, expected) in [
        (Mode::PredicatePanic, BehaviorFault::Panicked),
        (Mode::PredicateWrongType, BehaviorFault::InvalidWait),
    ] {
        let mut f = Fixture::new(true, false);
        let bad = f.start(0, mode);
        let good = f.start(1, Mode::Complete);
        assert_eq!(f.tick(0, BehaviorPhase::Update).failures.len(), 1);
        assert_eq!(bad.status(), BehaviorStatus::Faulted(expected));
        assert_eq!(good.status(), BehaviorStatus::Completed);
    }
}

#[cfg(feature = "assets")]
#[test]
fn asset_handle_ready_waits_for_loading_and_resumes_immediately_when_done() {
    use acacia_core::AssetId;
    use acacia_loader::{Handle, Text, UntypedHandle};
    use acacia_scripting_core::assets::alloc_asset_handle;

    for declared in [false, true] {
        let mut f = Fixture::new(declared, false);
        let id = AssetId::new();
        let loader = Handle::<Text>::new(id);
        let raw = alloc_asset_handle(UntypedHandle::from_typed(&loader));
        assert!(acacia_loader::engine::handle_set_loading(&loader));
        let handle = crate::ctx::AssetHandle::<Text>::adopt(raw, id, crate::ctx::AssetSeam::local());

        let running = f.start(0, Mode::AssetReady(Box::new(handle.clone())));
        let r0 = f.tick(0, BehaviorPhase::Update);
        assert!(r0.failures.is_empty());
        assert_eq!(r0.steps, 1);
        assert_eq!(running.status(), BehaviorStatus::Running);

        assert_eq!(f.tick(1, BehaviorPhase::Update).steps, 0);
        assert_eq!(running.status(), BehaviorStatus::Running);

        assert!(acacia_loader::engine::handle_set_loaded(&loader, Text::new("arrived")));
        let r2 = f.tick(2, BehaviorPhase::Update);
        assert!(r2.failures.is_empty());
        assert_eq!(r2.steps, 1);
        assert_eq!(running.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 7);

        let immediate = f.start(0, Mode::AssetReady(Box::new(handle)));
        let r3 = f.tick(3, BehaviorPhase::Update);
        assert!(r3.failures.is_empty());
        assert_eq!(r3.steps, 2);
        assert_eq!(immediate.status(), BehaviorStatus::Completed);
        assert_eq!(f.state(0).value, 7);
    }
}
