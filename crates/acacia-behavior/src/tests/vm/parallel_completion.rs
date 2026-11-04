use crate::{BtNodeKind, ExecutionPhase, LayerStatus, ParallelPolicy};

use super::driver::{Driver, finish_on_completion, write_state, write_transition};
use super::parallel_regions::{
    assert_one_exit_per_activation, evaluate, regions_graph, write_root_parallel,
};
use super::{header, write_node, write_optional_string, write_string, write_u32};

/// An FSM that works until it reaches a terminal state, one for each result.
fn write_racer(bytes: &mut Vec<u8>, region: &str) {
    write_string(bytes, region);
    bytes.push(0);
    write_optional_string(bytes, Some("Working"));
    write_u32(bytes, 3);
    write_state(
        bytes,
        "Working",
        &[],
        &[],
        Some(&format!("{region}Tree")),
        None,
    );
    write_state(bytes, "Won", &[], &[], None, Some(LayerStatus::Success));
    write_state(bytes, "Lost", &[], &[], None, Some(LayerStatus::Failure));
    write_u32(bytes, 2);
    write_transition(bytes, "Working", "Won", 0.0, Some(&format!("{region}Wins")));
    write_transition(
        bytes,
        "Working",
        "Lost",
        0.0,
        Some(&format!("{region}Loses")),
    );
    write_string(bytes, &format!("{region}Tree"));
    bytes.push(1);
    write_node(bytes, BtNodeKind::Task, Some(&format!("{region}Task")), 0);
}

fn racing_graph(policy: ParallelPolicy) -> Vec<u8> {
    let mut bytes = header("Root", 5);
    write_root_parallel(&mut bytes, policy, "Left", "Right");
    write_racer(&mut bytes, "Left");
    write_racer(&mut bytes, "Right");
    bytes
}

#[test]
fn never_finishing_regions_keep_a_finish_graph_active_under_either_policy() {
    for policy in [ParallelPolicy::RequireAll, ParallelPolicy::RequireOne] {
        let mut driver = Driver::new(finish_on_completion(regions_graph(policy)));
        evaluate(&mut driver, &[]);

        for _ in 0..8 {
            assert_eq!(driver.tick(), LayerStatus::Running);
            assert_eq!(
                driver.take_trace(),
                ["task:GroundedTask", "task:LocomotionTask"]
            );
        }
        evaluate(&mut driver, &["AttackPressed", "BodyJump"]);

        assert_eq!(driver.vm.status(), LayerStatus::Running);
        assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
        assert_eq!(
            driver.exits.len(),
            2,
            "only the two transitions ended a task"
        );
    }
}

#[test]
fn require_all_finishes_after_both_regions_succeed_and_stops_the_finished_one_first() {
    let mut driver = Driver::new(finish_on_completion(racing_graph(
        ParallelPolicy::RequireAll,
    )));
    evaluate(&mut driver, &[]);
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:LeftTask", "task:RightTask"]
    );

    assert_eq!(
        evaluate(&mut driver, &["LeftWins"]),
        [
            "task:LeftTask",
            "exited:LeftTask:Preempted",
            "state:1",
            "task:RightTask",
        ]
    );
    assert_eq!(driver.vm.status(), LayerStatus::Running);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);

    assert_eq!(evaluate(&mut driver, &[]), ["task:RightTask"]);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);

    assert_eq!(
        evaluate(&mut driver, &["RightWins"]),
        ["task:RightTask", "exited:RightTask:Preempted", "state:1"]
    );
    assert_eq!(driver.vm.status(), LayerStatus::Success);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Finished);
    assert_one_exit_per_activation(&driver, &driver.exits);
}

#[test]
fn require_one_finishes_on_the_first_success_and_aborts_the_other_region() {
    let mut driver = Driver::new(finish_on_completion(racing_graph(
        ParallelPolicy::RequireOne,
    )));
    evaluate(&mut driver, &[]);
    evaluate(&mut driver, &[]);

    assert_eq!(
        evaluate(&mut driver, &["LeftWins"]),
        [
            "task:LeftTask",
            "exited:LeftTask:Preempted",
            "state:1",
            "task:RightTask",
            "exited:RightTask:Preempted",
        ]
    );
    assert_eq!(driver.vm.status(), LayerStatus::Success);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Finished);
    assert_one_exit_per_activation(&driver, &driver.exits);
}

#[test]
fn require_all_finishes_on_the_first_failure_and_aborts_the_other_region() {
    let mut driver = Driver::new(finish_on_completion(racing_graph(
        ParallelPolicy::RequireAll,
    )));
    evaluate(&mut driver, &[]);
    evaluate(&mut driver, &[]);

    assert_eq!(
        evaluate(&mut driver, &["LeftLoses"]),
        [
            "task:LeftTask",
            "exited:LeftTask:Preempted",
            "state:2",
            "task:RightTask",
            "exited:RightTask:Preempted",
        ]
    );
    assert_eq!(driver.vm.status(), LayerStatus::Failure);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Finished);
    assert_one_exit_per_activation(&driver, &driver.exits);
}

#[test]
fn a_repeating_graph_starts_both_regions_again_with_new_executions() {
    let mut driver = Driver::new(racing_graph(ParallelPolicy::RequireOne));
    evaluate(&mut driver, &[]);
    evaluate(&mut driver, &[]);
    let (left, right) = (
        driver.execution_of("LeftTask"),
        driver.execution_of("RightTask"),
    );

    evaluate(&mut driver, &["LeftWins"]);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    assert_one_exit_per_activation(&driver, &driver.exits);

    assert_eq!(evaluate(&mut driver, &[]), ["state:0", "state:0"]);
    assert_eq!(
        evaluate(&mut driver, &[]),
        ["task:LeftTask", "task:RightTask"]
    );
    assert_ne!(driver.execution_of("LeftTask"), left);
    assert_ne!(driver.execution_of("RightTask"), right);
}
