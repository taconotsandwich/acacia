use crate::{
    AbortPolicy, BehaviorClock, BehaviorGraph, BehaviorOutcome, BtNodeKind, ExecutionId,
    ExecutionPhase, ExitCause, FeedbackRejected, LayerStatus, ParallelPolicy, PausePolicy,
    TaskExit, VmFeedback,
};

use super::driver::{Driver, write_state, write_transition};
use super::{
    header, write_f32, write_i32, write_node, write_optional_status, write_optional_string,
    write_string, write_u32,
};

const GAMEPLAY: [&str; 3] = ["Grounded", "Airborne", "Attacking"];
const BODY: [&str; 5] = ["Locomotion", "Jump", "Land", "Pivot", "TurnInPlace"];

pub(super) fn write_root_parallel(
    bytes: &mut Vec<u8>,
    policy: ParallelPolicy,
    first: &str,
    second: &str,
) {
    write_string(bytes, "Root");
    bytes.push(1);
    bytes.push(BtNodeKind::Parallel as u8);
    write_optional_string(bytes, None);
    bytes.push(policy as u8);
    bytes.push(AbortPolicy::None as u8);
    write_i32(bytes, -1);
    write_f32(bytes, 0.0);
    bytes.push(0);
    write_u32(bytes, 2);
    write_node(bytes, BtNodeKind::Run, Some(first), 0);
    write_node(bytes, BtNodeKind::Run, Some(second), 0);
}

/// An FSM whose states each run one task `<State>Task` and exit through `Leave<State>`.
fn write_fsm(
    bytes: &mut Vec<u8>,
    region: &str,
    states: &[&str],
    moves: &[(&str, &str, &str)],
    completions: &[(&str, &str)],
) {
    write_string(bytes, region);
    bytes.push(0);
    write_optional_string(bytes, Some(states[0]));
    write_u32(bytes, states.len() as u32);
    for state in states {
        write_state(
            bytes,
            state,
            &[],
            &[&format!("Leave{state}")],
            Some(&format!("{state}Tree")),
            None,
        );
    }
    write_u32(bytes, (moves.len() + completions.len()) as u32);
    for (from, to, condition) in moves {
        write_transition(bytes, from, to, 0.0, Some(condition));
    }
    for (from, to) in completions {
        write_string(bytes, from);
        write_string(bytes, to);
        write_i32(bytes, 0);
        write_f32(bytes, 0.0);
        write_optional_string(bytes, None);
        write_optional_string(bytes, None);
        write_optional_status(bytes, Some(LayerStatus::Success));
    }
    for state in states {
        write_string(bytes, &format!("{state}Tree"));
        bytes.push(1);
        write_node(bytes, BtNodeKind::Task, Some(&format!("{state}Task")), 0);
    }
}

/// Root BT: Parallel(Run Gameplay, Run Body), with no way for either FSM to finish.
pub(super) fn regions_graph(policy: ParallelPolicy) -> Vec<u8> {
    let mut bytes = header("Root", 3 + GAMEPLAY.len() as u32 + BODY.len() as u32);
    write_root_parallel(&mut bytes, policy, "Gameplay", "Body");
    write_fsm(
        &mut bytes,
        "Gameplay",
        &GAMEPLAY,
        &[
            ("Grounded", "Airborne", "Jumped"),
            ("Airborne", "Grounded", "Landed"),
            ("Grounded", "Attacking", "AttackPressed"),
            ("Attacking", "Grounded", "AttackFinished"),
        ],
        &[("Attacking", "Grounded")],
    );
    write_fsm(
        &mut bytes,
        "Body",
        &BODY,
        &[
            ("Locomotion", "Jump", "BodyJump"),
            ("Jump", "Land", "BodyLand"),
            ("Land", "Locomotion", "BodyRecover"),
            ("Locomotion", "Pivot", "BodyPivot"),
            ("Pivot", "Locomotion", "BodyPivotDone"),
            ("Locomotion", "TurnInPlace", "BodyTurn"),
            ("TurnInPlace", "Locomotion", "BodyTurnDone"),
        ],
        &[],
    );
    bytes
}

pub(super) fn evaluate(driver: &mut Driver, conditions: &[&'static str]) -> Vec<String> {
    driver.true_conditions = conditions.to_vec();
    driver.tick();
    driver.true_conditions.clear();
    driver.take_trace()
}

/// Grounded and Locomotion, both tasks activated, with an empty trace.
fn started() -> Driver {
    let mut driver = Driver::new(regions_graph(ParallelPolicy::RequireAll));
    evaluate(&mut driver, &[]);
    evaluate(&mut driver, &[]);
    driver
}

fn attack(driver: &mut Driver) -> ExecutionId {
    evaluate(driver, &["AttackPressed"]);
    evaluate(driver, &[]);
    driver.execution_of("AttackingTask")
}

/// Attacking for the second time beside a body that has moved to Pivot.
fn mid_flight() -> Driver {
    let mut driver = started();
    attack(&mut driver);
    evaluate(&mut driver, &["AttackFinished"]);
    attack(&mut driver);
    evaluate(&mut driver, &["BodyPivot"]);
    evaluate(&mut driver, &[]);
    driver
}

fn runs_of(driver: &Driver, task: &str) -> Vec<(ExecutionId, bool)> {
    driver
        .tasks
        .iter()
        .filter(|(name, ..)| name == task)
        .map(|(_, execution, entered)| (*execution, *entered))
        .collect()
}

pub(super) fn assert_one_exit_per_activation(driver: &Driver, exits: &[TaskExit]) {
    let mut activated: Vec<u64> = driver
        .tasks
        .iter()
        .map(|(_, execution, _)| execution.to_bits())
        .collect();
    activated.sort_unstable();
    activated.dedup();
    let mut exited: Vec<u64> = exits.iter().map(|exit| exit.execution.to_bits()).collect();
    exited.sort_unstable();
    assert_eq!(exited, activated);
}

fn outcome(value: u64) -> BehaviorOutcome {
    BehaviorOutcome { kind: 7, value }
}

#[test]
fn both_regions_enter_on_the_first_evaluation_and_run_on_every_later_one() {
    let mut driver = Driver::new(regions_graph(ParallelPolicy::RequireAll));

    assert_eq!(evaluate(&mut driver, &[]), ["state:0", "state:0"]);
    for _ in 0..4 {
        assert_eq!(
            evaluate(&mut driver, &[]),
            ["task:GroundedTask", "task:LocomotionTask"]
        );
    }
}

#[test]
fn a_gameplay_transition_leaves_the_body_running() {
    let mut driver = started();
    let locomotion = driver.execution_of("LocomotionTask");

    assert_eq!(
        evaluate(&mut driver, &["AttackPressed"]),
        [
            "task:GroundedTask",
            "exited:GroundedTask:Preempted",
            "exit:LeaveGrounded",
            "state:2",
            "task:LocomotionTask",
        ]
    );
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:AttackingTask", "task:LocomotionTask"]
    );

    assert_eq!(
        runs_of(&driver, "LocomotionTask"),
        [(locomotion, true), (locomotion, false), (locomotion, false)]
    );
}

#[test]
fn a_body_transition_leaves_gameplay_running() {
    let mut driver = started();
    let grounded = driver.execution_of("GroundedTask");

    assert_eq!(
        evaluate(&mut driver, &["BodyJump"]),
        [
            "task:GroundedTask",
            "task:LocomotionTask",
            "exited:LocomotionTask:Preempted",
            "exit:LeaveLocomotion",
            "state:1",
        ]
    );
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:GroundedTask", "task:JumpTask"]
    );

    assert_eq!(
        runs_of(&driver, "GroundedTask"),
        [(grounded, true), (grounded, false), (grounded, false)]
    );
}

#[test]
fn both_regions_can_transition_in_one_evaluation_without_affecting_each_other() {
    let mut driver = started();

    assert_eq!(
        evaluate(&mut driver, &["Jumped", "BodyJump"]),
        [
            "task:GroundedTask",
            "exited:GroundedTask:Preempted",
            "exit:LeaveGrounded",
            "state:1",
            "task:LocomotionTask",
            "exited:LocomotionTask:Preempted",
            "exit:LeaveLocomotion",
            "state:1",
        ]
    );
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:AirborneTask", "task:JumpTask"]
    );
}

#[test]
fn the_body_can_walk_every_state_under_one_gameplay_execution() {
    let mut driver = started();
    let grounded = driver.execution_of("GroundedTask");

    for (condition, task) in [
        ("BodyJump", "JumpTask"),
        ("BodyLand", "LandTask"),
        ("BodyRecover", "LocomotionTask"),
        ("BodyPivot", "PivotTask"),
        ("BodyPivotDone", "LocomotionTask"),
        ("BodyTurn", "TurnInPlaceTask"),
        ("BodyTurnDone", "LocomotionTask"),
    ] {
        evaluate(&mut driver, &[condition]);
        assert_eq!(
            evaluate(&mut driver, &[]),
            ["task:GroundedTask".to_owned(), format!("task:{task}")]
        );
    }

    let gameplay = runs_of(&driver, "GroundedTask");
    assert!(gameplay.iter().all(|(execution, _)| *execution == grounded));
    assert_eq!(gameplay.iter().filter(|(_, entered)| *entered).count(), 1);
    assert!(driver.exits.iter().all(|exit| exit.execution != grounded));
}

#[test]
fn a_reentered_attack_is_a_new_execution_and_its_old_feedback_is_stale() {
    let mut driver = started();
    let first = attack(&mut driver);
    evaluate(&mut driver, &["AttackFinished"]);

    assert_eq!(
        driver.vm.post_feedback(first, outcome(1)),
        Err(FeedbackRejected::Stale)
    );

    let second = attack(&mut driver);
    assert_ne!(first, second);
    assert_eq!(
        runs_of(&driver, "AttackingTask"),
        [(first, true), (first, false), (second, true)]
    );
    assert_eq!(
        driver.vm.post_feedback(first, outcome(1)),
        Err(FeedbackRejected::Stale)
    );
    driver.vm.post_feedback(second, outcome(2)).expect("queued");

    assert_eq!(
        evaluate(&mut driver, &[]),
        ["feedback:2", "task:AttackingTask", "task:LocomotionTask"]
    );
    assert_eq!(
        driver.feedback,
        [VmFeedback {
            execution: second,
            outcome: outcome(2)
        }]
    );
}

#[test]
fn feedback_queued_for_an_attack_that_ended_first_is_dropped_not_delivered() {
    let mut driver = started();
    let first = attack(&mut driver);
    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    let forced = driver
        .vm
        .begin_force_state("Gameplay", "Grounded")
        .expect("force");
    driver.pump(forced);
    driver.take_trace();

    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:GroundedTask", "task:LocomotionTask"]
    );
    assert!(driver.feedback.is_empty());
    assert_eq!(driver.vm.dropped_feedback(), 1);
}

#[test]
fn feedback_reaches_only_the_execution_it_was_posted_for() {
    let mut driver = started();
    let attacking = attack(&mut driver);
    let locomotion = driver.execution_of("LocomotionTask");

    driver
        .vm
        .post_feedback(attacking, outcome(1))
        .expect("queued");
    driver
        .vm
        .post_feedback(locomotion, outcome(2))
        .expect("queued");
    driver
        .vm
        .post_feedback(attacking, outcome(3))
        .expect("queued");
    evaluate(&mut driver, &[]);

    assert_eq!(
        driver.feedback,
        [
            VmFeedback {
                execution: attacking,
                outcome: outcome(1)
            },
            VmFeedback {
                execution: locomotion,
                outcome: outcome(2)
            },
            VmFeedback {
                execution: attacking,
                outcome: outcome(3)
            },
        ]
    );
}

#[test]
fn an_attack_answered_by_its_feedback_leaves_beside_a_body_that_keeps_running() {
    let mut driver = started();
    let locomotion = driver.execution_of("LocomotionTask");
    let attacking = attack(&mut driver);
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:AttackingTask", "task:LocomotionTask"]
    );

    driver
        .vm
        .post_feedback(attacking, outcome(1))
        .expect("queued");
    // The leaf is managed: it sees the outcome in its feedback hook and answers its next tick.
    driver.succeeding_tasks = vec!["AttackingTask"];
    assert_eq!(
        evaluate(&mut driver, &[]),
        [
            "feedback:1",
            "task:AttackingTask",
            "exited:AttackingTask:Completed",
            "exit:LeaveAttacking",
            "state:0",
            "task:LocomotionTask",
        ]
    );
    driver.succeeding_tasks.clear();

    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:GroundedTask", "task:LocomotionTask"]
    );
    assert_eq!(driver.execution_of("LocomotionTask"), locomotion);
    assert_eq!(
        driver.vm.post_feedback(attacking, outcome(2)),
        Err(FeedbackRejected::Stale)
    );
}

#[test]
fn stop_tears_both_regions_down_child_first_with_one_exit_per_activation() {
    let mut driver = mid_flight();
    assert_eq!(
        driver.vm.capture_snapshot().active_path(),
        [
            "Root:bt",
            "Gameplay:Attacking",
            "AttackingTree:bt",
            "Body:Pivot",
            "PivotTree:bt",
        ]
    );

    driver.stop(ExitCause::Cancelled);

    assert_eq!(
        driver.take_trace(),
        [
            "exited:AttackingTask:Cancelled",
            "exit:LeaveAttacking",
            "exited:PivotTask:Cancelled",
            "exit:LeavePivot",
        ]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
    assert_eq!(driver.vm.capture_snapshot().active_path(), ["Root:bt"]);
    assert_one_exit_per_activation(&driver, &driver.exits);
}

#[test]
fn reset_tears_both_regions_down_child_first_and_starts_them_again() {
    let mut driver = mid_flight();
    let (attacking, pivot) = (
        driver.execution_of("AttackingTask"),
        driver.execution_of("PivotTask"),
    );

    driver.reset();

    assert_eq!(
        driver.take_trace(),
        [
            "exited:AttackingTask:Reset",
            "exit:LeaveAttacking",
            "exited:PivotTask:Reset",
            "exit:LeavePivot",
        ]
    );
    assert_one_exit_per_activation(&driver, &driver.exits);

    assert_eq!(evaluate(&mut driver, &[]), ["state:0", "state:0"]);
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:GroundedTask", "task:LocomotionTask"]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    assert_eq!(
        driver.vm.post_feedback(attacking, outcome(1)),
        Err(FeedbackRejected::Stale)
    );
    assert_eq!(
        driver.vm.post_feedback(pivot, outcome(1)),
        Err(FeedbackRejected::Stale)
    );
}

#[test]
fn replacing_the_graph_tears_both_regions_down_child_first_under_the_old_leaves() {
    let mut driver = mid_flight();
    let replacement = BehaviorGraph::from_runtime_bytes(&regions_graph(ParallelPolicy::RequireOne))
        .expect("replacement");

    let first = driver.vm.begin_swap(replacement, false).expect("swap");
    driver.pump(first);

    assert_eq!(
        driver.take_trace(),
        [
            "exited:AttackingTask:Replaced",
            "exit:LeaveAttacking",
            "exited:PivotTask:Replaced",
            "exit:LeavePivot",
        ]
    );
    assert_one_exit_per_activation(&driver, &driver.exits);
    assert_eq!(evaluate(&mut driver, &[]), ["state:0", "state:0"]);
}

#[test]
fn owner_release_ends_both_regions_child_first_without_managed_code() {
    let mut driver = mid_flight();
    let (attacking, pivot) = (
        driver.execution_of("AttackingTask"),
        driver.execution_of("PivotTask"),
    );
    let mut exits = std::mem::take(&mut driver.exits);

    let released = driver.vm.release_owner();

    assert_eq!(
        released
            .iter()
            .map(|exit| (exit.execution, exit.cause))
            .collect::<Vec<_>>(),
        [
            (attacking, ExitCause::OwnerLost),
            (pivot, ExitCause::OwnerLost)
        ]
    );
    assert!(driver.take_trace().is_empty());
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
    exits.extend(released);
    assert_one_exit_per_activation(&driver, &exits);
    assert!(driver.vm.release_owner().is_empty());
}

#[test]
fn a_state_entered_but_not_yet_evaluated_has_no_task_to_exit() {
    let mut driver = started();
    evaluate(&mut driver, &["AttackPressed"]);

    driver.stop(ExitCause::Cancelled);

    assert_eq!(
        driver.take_trace(),
        [
            "exit:LeaveAttacking",
            "exited:LocomotionTask:Cancelled",
            "exit:LeaveLocomotion",
        ]
    );
    assert_one_exit_per_activation(&driver, &driver.exits);
}

#[test]
fn a_lower_rate_clock_keeps_both_regions_in_step() {
    let mut driver = Driver::new(regions_graph(ParallelPolicy::RequireAll));
    driver
        .vm
        .configure_clock(BehaviorClock::Frame, 4, 0, PausePolicy::Freeze)
        .expect("valid clock");
    let advance = |driver: &mut Driver, steps: std::ops::RangeInclusive<u64>| {
        for step in steps {
            driver.step(BehaviorClock::Frame, step, 0.25);
        }
        driver.take_trace()
    };

    assert!(advance(&mut driver, 1..=3).is_empty());
    assert_eq!(advance(&mut driver, 4..=4), ["state:0", "state:0"]);
    assert!(advance(&mut driver, 5..=7).is_empty());
    assert_eq!(
        advance(&mut driver, 8..=8),
        ["task:GroundedTask", "task:LocomotionTask"]
    );

    driver.true_conditions = vec!["AttackPressed", "BodyPivot"];
    assert!(advance(&mut driver, 9..=11).is_empty());
    assert_eq!(
        advance(&mut driver, 12..=12),
        [
            "task:GroundedTask",
            "exited:GroundedTask:Preempted",
            "exit:LeaveGrounded",
            "state:2",
            "task:LocomotionTask",
            "exited:LocomotionTask:Preempted",
            "exit:LeaveLocomotion",
            "state:3",
        ]
    );
    driver.true_conditions.clear();

    assert!(advance(&mut driver, 13..=15).is_empty());
    assert_eq!(
        advance(&mut driver, 16..=16),
        ["task:AttackingTask", "task:PivotTask"]
    );
    assert_eq!(
        driver.task_deltas, [1.0; 6],
        "every run sees the full interval"
    );

    driver
        .vm
        .post_feedback(driver.execution_of("AttackingTask"), outcome(1))
        .expect("queued");
    assert!(advance(&mut driver, 17..=19).is_empty());
    assert_eq!(
        advance(&mut driver, 20..=20),
        ["feedback:1", "task:AttackingTask", "task:PivotTask"]
    );
}
