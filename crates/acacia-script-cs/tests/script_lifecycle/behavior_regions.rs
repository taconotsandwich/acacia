use super::*;
use acacia_behavior::{
    BehaviorClock, BehaviorOutcome, BehaviorVm, ExecutionPhase, ExitCause, LayerStatus, LeafKind,
    LeafResult, PausePolicy, VmYield,
};

const ATTACK_PRESSED: i32 = 1;
const ATTACK_FINISHED: i32 = 2;
const BODY_PIVOT: i32 = 4;
const FINISH: u64 = 99;

fn condition_setter(runtime: &CoreClrRuntime, assembly_dll: &Path) -> extern "C" fn(i32) {
    // SAFETY: the setter is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    unsafe { resolve(runtime, assembly_dll, "SetBehaviorRegionConditions") }
}

#[test]
fn agent_brain_runs_gameplay_and_body_regions_in_parallel() {
    const FRAME: i32 = 1;
    const QUEUED: i32 = 0;
    const STALE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let set_conditions = condition_setter(runtime, &assembly_dll);
    let with = |brain: &mut Brain, conditions: i32| {
        set_conditions(conditions);
        let events = brain.update();
        set_conditions(0);
        events
    };
    let start = |brain: &mut Brain| {
        assert!(brain.update().is_empty());
        let both = brain.update();
        assert_eq!(shapes(&both), ["grounded", "locomotion"]);
        execution_of(&both, "locomotion")
    };
    let attack_and_pivot = |brain: &mut Brain| {
        with(brain, ATTACK_PRESSED | BODY_PIVOT);
        let running = brain.update();
        assert_eq!(shapes(&running), ["enter:regions:2", "tick:1", "pivot"]);
        running
    };
    let teardown = |cause: &str| {
        [
            format!("exit:{cause}"),
            format!("task:script-test.hold:{cause}:Running"),
            "leave:Attacking".to_owned(),
            format!("task:PivotWork:{cause}:Running"),
            "leave:Pivot".to_owned(),
        ]
    };
    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorRegionsBrain");
    let locomotion = start(&mut brain);

    // A gameplay transition leaves the body's activation alone, and the reverse.
    let attacked = with(&mut brain, ATTACK_PRESSED);
    assert_eq!(
        shapes(&attacked),
        [
            "grounded",
            "task:GroundedWork:Preempted:Running",
            "locomotion"
        ]
    );
    assert_eq!(execution_of(&attacked, "locomotion"), locomotion);
    let attacking = brain.update();
    assert_eq!(
        shapes(&attacking),
        ["enter:regions:2", "tick:1", "locomotion"]
    );
    let first = execution_of(&attacking, "tick:1");
    let pivoting = with(&mut brain, BODY_PIVOT);
    assert_eq!(
        shapes(&pivoting),
        [
            "tick:2",
            "locomotion",
            "task:LocomotionWork:Preempted:Running"
        ]
    );
    assert_eq!(execution_of(&pivoting, "tick:2"), first);

    // A re-entered attack is a new execution with clean state, and the old one is stale.
    assert_eq!(
        shapes(&with(&mut brain, ATTACK_FINISHED)),
        [
            "tick:3",
            "exit:Preempted",
            "task:script-test.hold:Preempted:Running",
            "leave:Attacking",
            "pivot"
        ]
    );
    assert_eq!(brain.post(first, 1), STALE);
    with(&mut brain, ATTACK_PRESSED);
    let attacking = brain.update();
    assert_eq!(shapes(&attacking), ["enter:regions:2", "tick:1", "pivot"]);
    let second = execution_of(&attacking, "tick:1");
    assert!(second > first);

    // Feedback reaches the task hook only for the task's own execution.
    assert_eq!(brain.post(second, 5), QUEUED);
    assert_eq!(brain.post(execution_of(&attacking, "pivot"), 6), QUEUED);
    assert_eq!(
        shapes(&brain.update()),
        [
            "hook:7:5",
            "feedback:7:5",
            "feedback:7:6",
            "tick:2",
            "pivot"
        ]
    );

    // A lower rate keeps both regions in step.
    brain.configure(FRAME, 4);
    let evaluations = (0..8)
        .map(|_| brain.update())
        .filter(|events| !events.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(evaluations.len(), 2);
    assert_eq!(shapes(&evaluations[0]), ["tick:3", "pivot"]);
    assert_eq!(shapes(&evaluations[1]), ["tick:4", "pivot"]);
    brain.configure(FRAME, 1);

    // The typed task waits for its feedback, then the state leaves and the body stays put.
    assert_eq!(brain.post(second, FINISH), QUEUED);
    let pivot = execution_of(&attacking, "pivot");
    let finished = brain.update();
    assert_eq!(
        shapes(&finished),
        [
            "hook:7:99",
            "feedback:7:99",
            "tick:5",
            "exit:Completed",
            "task:script-test.hold:Completed:Success",
            "leave:Attacking",
            "pivot"
        ]
    );
    assert_eq!(execution_of(&finished, "pivot"), pivot);
    assert_eq!(brain.post(second, 1), STALE);
    with(&mut brain, ATTACK_PRESSED);
    assert_eq!(
        shapes(&brain.update()),
        ["enter:regions:2", "tick:1", "pivot"]
    );

    // Every way down ends both regions child-first, with one exit per activation.
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    assert_eq!(shapes(&brain.events()), teardown("Disabled"));
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 1)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    start(&mut brain);
    attack_and_pivot(&mut brain);
    assert_eq!(
        brain.within_world(|brain| (brain.restart)(brain.gc_handle)),
        0
    );
    assert_eq!(shapes(&brain.events()), teardown("Reset"));
    start(&mut brain);
    attack_and_pivot(&mut brain);
    assert_eq!(brain.within_world(|brain| (brain.swap)(brain.gc_handle)), 0);
    assert_eq!(shapes(&brain.update()), teardown("Replaced"));

    // Releasing the owner reaches the typed task and nothing else.
    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorRegionsBrain");
    start(&mut brain);
    let running = attack_and_pivot(&mut brain);
    assert_eq!(
        brain.within_world(|brain| acacia_script_cs::ffi::script::acacia_script_detach(
            FfiEntity::from(brain.entity),
            FfiScriptTypeId(brain.type_id.0),
        )),
        acacia_script_cs::StatusCode::Ok
    );
    assert_eq!(brain.native_instances(), 0);
    let released = brain.events();
    assert_eq!(shapes(&released), ["exit:OwnerLost"]);
    assert_eq!(identity(&released[0]).1, execution_of(&running, "tick:1"));
}

/// The fixture's leaves, answered here instead of in managed code.
struct NativelyDriven {
    vm: BehaviorVm,
    finishing: bool,
}

impl NativelyDriven {
    fn step(&mut self, brain: &Brain, conditions: i32) {
        let step = brain.world.resource::<TimeResource>().frame_count;
        let first = self
            .vm
            .begin_step(BehaviorClock::Frame, step, DELTA)
            .expect("the native step must begin");
        self.answer(first, conditions);
    }

    fn answer(&mut self, mut yielded: VmYield, conditions: i32) {
        loop {
            yielded = match yielded {
                VmYield::Complete(_) => return,
                VmYield::TaskExited(_) | VmYield::StateChanged(_) => {
                    self.vm.continue_event().expect("event delivered")
                }
                VmYield::Feedback(feedback) => {
                    self.finishing = feedback.outcome.value == FINISH;
                    self.vm.continue_event().expect("feedback delivered")
                }
                VmYield::Leaf(request) => {
                    let result = self.leaf_result(request.index, request.kind, conditions);
                    self.vm.submit(result).expect("leaf answered")
                }
            };
        }
    }

    fn leaf_result(&mut self, index: u32, kind: LeafKind, conditions: i32) -> LeafResult {
        let name = self.vm.graph().required_leaves()[index as usize].name();
        match kind {
            LeafKind::Action => LeafResult::Action,
            LeafKind::Condition => LeafResult::Condition(
                conditions
                    & match name {
                        "AttackPressed" => ATTACK_PRESSED,
                        "AttackFinished" => ATTACK_FINISHED,
                        "BodyPivot" => BODY_PIVOT,
                        other => panic!("the fixture has no condition {other}"),
                    }
                    != 0,
            ),
            LeafKind::Task => {
                let finished = name == "script-test.hold" && std::mem::take(&mut self.finishing);
                LeafResult::Task(if finished {
                    LayerStatus::Success
                } else {
                    LayerStatus::Running
                })
            }
        }
    }
}

fn read_live_vm<R>(brain: &Brain, read: impl FnOnce(&BehaviorVm) -> R) -> R {
    let set = brain
        .world
        .get_component::<BehaviorRuntimeSet>(brain.entity)
        .expect("a running brain has a native instance");
    let (_, instance) = set
        .iter()
        .next()
        .expect("a running brain has a native instance");
    read(instance.vm())
}

/// A brain run through managed code and a VM driven directly here, given the same answers, report
/// the same execution after every frame and every way down, so nothing the native boundary carries
/// changes what runs.
#[test]
fn agent_brain_matches_a_natively_driven_execution() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let set_conditions = condition_setter(runtime, &assembly_dll);
    let mut brain = Brain::created_by(runtime, &assembly_dll, "CreateBehaviorRegionsBrain");
    brain.update();

    let mut native = NativelyDriven {
        vm: BehaviorVm::new(read_live_vm(&brain, |vm| vm.graph().clone())),
        finishing: false,
    };
    native
        .vm
        .configure_clock(BehaviorClock::Frame, 1, 0, PausePolicy::Freeze)
        .expect("the clock configuration must be accepted");
    native.step(&brain, 0);
    let frames = |brain: &mut Brain, native: &mut NativelyDriven, conditions: &[i32]| {
        for conditions in conditions.iter().copied() {
            set_conditions(conditions);
            brain.update();
            set_conditions(0);
            native.step(brain, conditions);
        }
    };
    let active = |vm: &BehaviorVm| {
        vm.inspect()
            .states
            .into_iter()
            .map(|state| state.state)
            .collect::<Vec<_>>()
    };

    frames(
        &mut brain,
        &mut native,
        &[0, ATTACK_PRESSED, 0, BODY_PIVOT, 0, ATTACK_FINISHED],
    );
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );
    assert_eq!(active(&native.vm), ["Grounded", "Pivot"]);

    // A task finishing on feedback leaves its state in both.
    frames(&mut brain, &mut native, &[ATTACK_PRESSED, 0]);
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );
    assert_eq!(active(&native.vm), ["Attacking", "Pivot"]);
    let hold = native
        .vm
        .inspect()
        .tasks
        .into_iter()
        .find(|task| task.leaf == "script-test.hold")
        .expect("the attack holds its task")
        .execution;
    assert_eq!(brain.post(hold.to_bits(), FINISH), 0);
    native
        .vm
        .post_feedback(
            hold,
            BehaviorOutcome {
                kind: 7,
                value: FINISH,
            },
        )
        .expect("the feedback must queue");
    frames(&mut brain, &mut native, &[0]);
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );
    assert_eq!(active(&native.vm), ["Grounded", "Pivot"]);

    // Restarting and disabling tear both down the same way.
    assert_eq!(
        brain.within_world(|brain| (brain.restart)(brain.gc_handle)),
        0
    );
    let restart = native
        .vm
        .begin_reset()
        .expect("the native reset must begin");
    native.answer(restart, 0);
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );

    frames(
        &mut brain,
        &mut native,
        &[0, 0, ATTACK_PRESSED | BODY_PIVOT, 0],
    );
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );
    assert_eq!(active(&native.vm), ["Attacking", "Pivot"]);
    assert_eq!(
        brain.within_world(|brain| (brain.set_enabled)(brain.gc_handle, 0)),
        0
    );
    acacia_script_cs::systems::script_active_transitions(&mut brain.world);
    let stop = native
        .vm
        .begin_stop(ExitCause::Disabled)
        .expect("the native stop must begin");
    native.answer(stop, 0);
    assert_eq!(
        read_live_vm(&brain, BehaviorVm::inspect),
        native.vm.inspect()
    );
    assert_eq!(native.vm.phase(), ExecutionPhase::Stopped);
}
