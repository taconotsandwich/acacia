use super::*;

#[test]
fn agent_brain_runs_gameplay_and_body_regions_in_parallel() {
    const ATTACK_PRESSED: i32 = 1;
    const ATTACK_FINISHED: i32 = 2;
    const BODY_PIVOT: i32 = 4;
    const FRAME: i32 = 1;
    const FINISH: u64 = 99;
    const QUEUED: i32 = 0;
    const STALE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    // SAFETY: the setter is an `[UnmanagedCallersOnly]` method with exactly this signature, and
    // the shared runtime stays loaded.
    let set_conditions: extern "C" fn(i32) =
        unsafe { resolve(runtime, &assembly_dll, "SetBehaviorRegionConditions") };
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
