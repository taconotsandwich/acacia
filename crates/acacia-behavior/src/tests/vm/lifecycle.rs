use crate::{
    BehaviorGraph, BehaviorVm, BtNodeKind, ExecutionPhase, ExitCause, LayerStatus, LeafKind,
    LeafResult, VmError, VmYield,
};

use super::driver::{
    Driver, delayed_graph, finish_on_completion, guarded_graph, nested_graph, sequence_graph,
    started_nested, terminal_state_graph, write_state, write_transition,
};
use super::{header, write_node, write_optional_string, write_string, write_u32};

#[test]
fn reentering_a_task_creates_a_new_execution_while_running_keeps_it() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.tick();
    assert_eq!(driver.tasks.len(), 2);
    assert_eq!(driver.tasks[0].1, driver.tasks[1].1);
    assert_eq!(
        (driver.tasks[0].2, driver.tasks[1].2),
        (true, false),
        "only the first request of an activation is an entry"
    );

    driver.succeeding_tasks = vec!["First", "Second"];
    driver.tick();
    driver.tick();
    let first_runs = driver
        .tasks
        .iter()
        .filter(|(name, ..)| name == "First")
        .map(|(_, execution, entered)| (*execution, *entered))
        .collect::<Vec<_>>();
    assert_eq!(first_runs.len(), 4);
    assert_eq!(first_runs[2].0, first_runs[0].0);
    assert_ne!(first_runs[3].0, first_runs[0].0);
    assert!(first_runs[3].1);
    assert_eq!(
        driver
            .exits
            .iter()
            .filter(|exit| exit.execution == first_runs[0].0)
            .count(),
        1
    );
}

#[test]
fn immediate_success_exits_once_before_the_parent_continues() {
    let mut driver = Driver::new(sequence_graph());
    driver.succeeding_tasks = vec!["First", "Second"];

    assert_eq!(driver.tick(), LayerStatus::Success);

    assert_eq!(
        driver.take_trace(),
        [
            "task:First",
            "exited:First:Completed",
            "task:Second",
            "exited:Second:Completed",
        ]
    );
    assert!(
        driver
            .exits
            .iter()
            .all(|exit| exit.status == LayerStatus::Success)
    );
    assert_ne!(driver.exits[0].execution, driver.exits[1].execution);
}

#[test]
fn a_running_task_that_succeeds_exits_once_with_its_status() {
    let mut driver = Driver::new(sequence_graph());
    assert_eq!(driver.tick(), LayerStatus::Running);
    driver.take_trace();

    driver.succeeding_tasks = vec!["First"];
    assert_eq!(driver.tick(), LayerStatus::Running);

    assert_eq!(
        driver.take_trace(),
        ["task:First", "exited:First:Completed", "task:Second"]
    );
    assert_eq!(driver.exits.len(), 1);
    assert_eq!(driver.exits[0].status, LayerStatus::Success);
}

#[test]
fn a_failing_task_exits_once_and_fails_its_parent() {
    let mut driver = Driver::new(sequence_graph());
    assert_eq!(driver.tick(), LayerStatus::Running);
    driver.take_trace();

    driver.failing_tasks = vec!["First"];
    assert_eq!(driver.tick(), LayerStatus::Failure);

    assert_eq!(
        driver.take_trace(),
        ["task:First", "exited:First:Completed"]
    );
    assert_eq!(driver.exits.len(), 1);
    assert_eq!(driver.exits[0].status, LayerStatus::Failure);
}

#[test]
fn tasks_that_never_started_receive_no_exit() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.take_trace();

    driver.stop(ExitCause::Cancelled);

    assert_eq!(driver.take_trace(), ["exited:First:Cancelled"]);
    assert_eq!(driver.exits[0].status, LayerStatus::Running);
}

#[test]
fn nested_cancellation_tears_down_children_before_parents() {
    let mut driver = Driver::new(nested_graph());
    driver.tick();
    assert_eq!(driver.take_trace(), ["action:EnterAttack", "state:0"]);
    driver.tick();
    assert_eq!(driver.take_trace(), ["task:Outer", "state:0"]);
    driver.tick();
    assert_eq!(driver.take_trace(), ["task:Outer", "task:Inner"]);

    driver.stop(ExitCause::Cancelled);

    assert_eq!(
        driver.take_trace(),
        [
            "exited:Outer:Cancelled",
            "exited:Inner:Cancelled",
            "exit:ExitInner",
            "exit:ExitAttack",
        ]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
    assert_eq!(driver.vm.begin_tick(0.25), Err(VmError::NotActive));
    assert_eq!(
        driver.vm.begin_force_state("Root", "Idle"),
        Err(VmError::NotActive)
    );
}

/// A root tree whose `Run` nodes hold FSM `Hosted` open, in state `A` with one task.
fn hosted_graph(runs: u32) -> Vec<u8> {
    let mut bytes = header("Root", 3);
    write_string(&mut bytes, "Root");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Parallel, None, runs);
    for _ in 0..runs {
        write_node(&mut bytes, BtNodeKind::Run, Some("Hosted"), 0);
    }

    write_string(&mut bytes, "Hosted");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("A"));
    write_u32(&mut bytes, 2);
    write_state(&mut bytes, "A", &[], &["LeaveA"], Some("ATree"), None);
    write_state(&mut bytes, "B", &[], &[], None, None);
    write_u32(&mut bytes, 1);
    write_transition(&mut bytes, "A", "B", 5.0, Some("Hurry"));

    write_string(&mut bytes, "ATree");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Task, Some("AWork"), 0);
    bytes
}

#[test]
fn force_state_reaches_a_region_a_run_node_holds_open() {
    let mut driver = Driver::new(hosted_graph(1));
    driver.tick();
    driver.tick();
    driver.take_trace();

    let forced = driver.vm.begin_force_state("Hosted", "B").expect("force");
    driver.pump(forced);

    assert_eq!(
        driver.take_trace(),
        ["exited:AWork:Preempted", "exit:LeaveA", "state:1"]
    );
    assert_eq!(
        driver.vm.capture_snapshot().active_path(),
        ["Root:bt", "Hosted:B"]
    );
}

#[test]
fn force_state_refuses_a_region_run_nodes_hold_open_twice() {
    let mut driver = Driver::new(hosted_graph(2));
    driver.tick();

    assert!(matches!(
        driver.vm.begin_force_state("Hosted", "B"),
        Err(VmError::AmbiguousRegion(region)) if region == "Hosted"
    ));
}

#[test]
fn force_state_still_refuses_a_region_nothing_holds_open() {
    let mut driver = started_nested();
    driver.true_conditions = vec!["ToIdle"];
    driver.tick();

    assert!(matches!(
        driver.vm.begin_force_state("Nested", "Inner"),
        Err(VmError::InactiveRegion(region)) if region == "Nested"
    ));
}

#[test]
fn a_snapshot_reports_the_states_and_timers_of_regions_under_run_but_not_their_nodes() {
    let mut driver = Driver::new(hosted_graph(1));
    driver.tick();
    driver.true_conditions = vec!["Hurry"];
    driver.tick();

    let snapshot = driver.vm.capture_snapshot();

    assert_eq!(snapshot.active_path(), ["Root:bt", "Hosted:A", "ATree:bt"]);
    assert_eq!(snapshot.active_delays().len(), 1);
    assert_eq!(
        snapshot
            .node_statuses()
            .iter()
            .map(|node| node.path())
            .collect::<Vec<_>>(),
        ["0", "0/0"]
    );
}

#[test]
fn stop_is_idempotent_and_rejects_causes_it_does_not_own() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    assert_eq!(
        driver.vm.begin_stop(ExitCause::Replaced),
        Err(VmError::InvalidStopCause(ExitCause::Replaced))
    );

    driver.stop(ExitCause::Disabled);
    assert_eq!(driver.exits[0].cause, ExitCause::Disabled);
    driver.stop(ExitCause::Disabled);
    assert_eq!(driver.exits.len(), 1);
}

#[test]
fn state_exit_runs_once_on_transition_and_reentry_gets_a_new_identity() {
    let mut driver = started_nested();

    driver.true_conditions = vec!["ToIdle"];
    driver.tick();
    assert_eq!(
        driver.take_trace(),
        [
            "task:Outer",
            "task:Inner",
            "exited:Outer:Preempted",
            "exited:Inner:Preempted",
            "exit:ExitInner",
            "exit:ExitAttack",
            "state:1",
        ]
    );

    driver.true_conditions = vec!["ToAttack"];
    driver.tick();
    let distinct = driver
        .states
        .iter()
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(driver.states.len(), 4);
    assert_eq!(distinct.len(), 4);
}

#[test]
fn state_leaves_carry_the_identity_of_their_state_activation() {
    let mut vm = Driver::new(nested_graph()).vm;
    let VmYield::Leaf(enter) = vm.begin_tick(0.25).expect("first tick") else {
        panic!("entering Attack should run its action");
    };
    let entered = enter.execution.expect("enter action execution");
    assert!(!enter.exit_action);
    let VmYield::StateChanged(change) = vm.submit(LeafResult::Action).expect("enter action") else {
        panic!("state change follows the enter action");
    };
    assert_eq!(change.execution, entered);
    assert_eq!(
        vm.continue_event().expect("state change delivered"),
        VmYield::Complete(LayerStatus::Running)
    );

    let mut condition_execution = None;
    let mut pending = vm.begin_tick(0.25).expect("second tick");
    loop {
        pending = match pending {
            VmYield::Complete(_) => break,
            VmYield::TaskExited(_) | VmYield::StateChanged(_) | VmYield::Feedback(_) => {
                vm.continue_event().expect("event delivered")
            }
            VmYield::Leaf(request) => match request.kind {
                LeafKind::Condition => {
                    condition_execution = request.execution;
                    vm.submit(LeafResult::Condition(false)).expect("condition")
                }
                LeafKind::Task => vm
                    .submit(LeafResult::Task(LayerStatus::Running))
                    .expect("task"),
                LeafKind::Action => vm.submit(LeafResult::Action).expect("action"),
            },
        };
    }
    assert_eq!(condition_execution, Some(entered));

    let mut exit_action = None;
    let mut pending = vm.begin_stop(ExitCause::Cancelled).expect("stop");
    loop {
        pending = match pending {
            VmYield::Complete(_) => break,
            VmYield::TaskExited(_) | VmYield::StateChanged(_) | VmYield::Feedback(_) => {
                vm.continue_event().expect("event delivered")
            }
            VmYield::Leaf(request) => {
                if request.index == exit_index(&vm, "ExitAttack") {
                    exit_action = Some(request);
                }
                vm.submit(LeafResult::Action).expect("exit action")
            }
        };
    }
    let exit_action = exit_action.expect("root state exit action ran");
    assert!(exit_action.exit_action);
    assert_eq!(exit_action.execution, Some(entered));
}

fn exit_index(vm: &BehaviorVm, name: &str) -> u32 {
    vm.graph()
        .required_leaves()
        .iter()
        .position(|leaf| leaf.name() == name)
        .expect("leaf exists") as u32
}

#[test]
fn replacement_tears_down_under_the_old_revision_before_the_new_graph_activates() {
    let mut driver = started_nested();
    let old_task = driver.execution_of("Inner");
    let old_state = driver.states[0];

    let replacement = BehaviorGraph::from_runtime_bytes(&nested_graph()).expect("replacement");
    let mut pending = driver.vm.begin_swap(replacement, false).expect("swap");
    let mut order = Vec::new();
    loop {
        assert!(
            matches!(pending, VmYield::Complete(_)) || driver.vm.graph_revision() == 1,
            "old leaves must be delivered under the old revision"
        );
        pending = match pending {
            VmYield::Complete(_) => break,
            VmYield::TaskExited(exit) => {
                order.push((exit.index, exit.cause));
                driver.vm.continue_event().expect("exit delivered")
            }
            VmYield::Leaf(_) => driver.vm.submit(LeafResult::Action).expect("exit action"),
            VmYield::StateChanged(_) | VmYield::Feedback(_) => {
                panic!("replacement enters no state and delivers no outcome during teardown")
            }
        };
    }
    assert_eq!(driver.vm.graph_revision(), 2);
    assert_eq!(order.len(), 2);
    assert!(order.iter().all(|(_, cause)| *cause == ExitCause::Replaced));

    driver.tick();
    driver.tick();
    driver.tick();
    assert!(driver.execution_of("Inner") > old_task);
    assert!(driver.states[2] > old_state);
}

#[test]
fn replacement_reactivates_a_stopped_execution() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.stop(ExitCause::Cancelled);

    let replacement = BehaviorGraph::from_runtime_bytes(&sequence_graph()).expect("replacement");
    let first = driver.vm.begin_swap(replacement, false).expect("swap");
    driver.pump(first);

    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    assert_eq!(driver.exits.len(), 1, "stopped tasks do not exit twice");
    driver.tick();
    assert_eq!(driver.vm.status(), LayerStatus::Running);
}

#[test]
fn restart_tears_down_and_creates_new_identities() {
    let mut driver = started_nested();
    let old_task = driver.execution_of("Outer");
    let old_state = driver.states[0];

    assert_eq!(driver.reset(), LayerStatus::Running);
    assert_eq!(
        driver.take_trace(),
        [
            "exited:Outer:Reset",
            "exited:Inner:Reset",
            "exit:ExitInner",
            "exit:ExitAttack",
        ]
    );

    driver.tick();
    driver.tick();
    assert_ne!(driver.execution_of("Outer"), old_task);
    assert_ne!(driver.states[2], old_state);
    assert_eq!(driver.exits.len(), 2);
}

#[test]
fn restart_reactivates_stopped_and_finished_executions() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.stop(ExitCause::Cancelled);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);

    driver.reset();
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    assert_eq!(driver.exits.len(), 1);
    assert_eq!(driver.vm.status(), LayerStatus::Running);
    driver.tick();
    assert_ne!(driver.execution_of("First"), driver.exits[0].execution);
}

#[test]
fn cancelling_teardown_finishes_it_without_managed_code() {
    let mut driver = started_nested();

    let first = driver.vm.begin_stop(ExitCause::Cancelled).expect("stop");
    assert!(matches!(first, VmYield::TaskExited(_)));
    driver.vm.cancel_operation().expect("cancel teardown");

    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
    assert_eq!(driver.vm.cancel_operation(), Err(VmError::NoOperation));
    assert!(driver.vm.release_owner().is_empty());
}

#[test]
fn owner_release_ends_active_tasks_and_skips_managed_code() {
    let mut driver = started_nested();
    let (outer, inner) = (driver.execution_of("Outer"), driver.execution_of("Inner"));

    let exits = driver.vm.release_owner();

    assert_eq!(
        exits
            .iter()
            .map(|exit| (exit.execution, exit.status, exit.cause))
            .collect::<Vec<_>>(),
        vec![
            (outer, LayerStatus::Running, ExitCause::OwnerLost),
            (inner, LayerStatus::Running, ExitCause::OwnerLost),
        ]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
    assert!(driver.vm.release_owner().is_empty());
}

#[test]
fn owner_release_finishes_a_teardown_in_flight_without_repeating_exits() {
    let mut driver = started_nested();
    let inner = driver.execution_of("Inner");

    let first = driver.vm.begin_stop(ExitCause::Cancelled).expect("stop");
    assert!(matches!(first, VmYield::TaskExited(_)));

    let exits = driver.vm.release_owner();

    assert_eq!(
        exits
            .iter()
            .map(|exit| (exit.execution, exit.cause))
            .collect::<Vec<_>>(),
        vec![(inner, ExitCause::Cancelled)]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
}

#[test]
fn pause_preserves_the_execution_and_freezes_its_time() {
    let mut driver = Driver::new(delayed_graph());
    driver.tick();
    driver.tick();
    let elapsed = driver.vm.capture_snapshot().active_delays()[0].elapsed();
    driver.take_trace();

    driver.vm.pause().expect("pause");
    assert!(driver.vm.is_paused());
    assert_eq!(
        driver.vm.begin_tick(10.0),
        Ok(VmYield::Complete(LayerStatus::Running))
    );
    assert_eq!(
        driver.vm.capture_snapshot().active_delays()[0].elapsed(),
        elapsed
    );

    driver.vm.resume().expect("resume");
    driver.tick();
    assert!(driver.vm.capture_snapshot().active_delays()[0].elapsed() > elapsed);
    assert_eq!(driver.take_trace(), Vec::<String>::new());
}

#[test]
fn paused_task_resumes_as_the_same_activation() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    let execution = driver.execution_of("First");

    driver.vm.pause().expect("pause");
    driver.tick();
    driver.vm.resume().expect("resume");
    driver.tick();

    assert_eq!(driver.tasks.len(), 2);
    assert_eq!(driver.tasks[1].1, execution);
    assert!(!driver.tasks[1].2);
    assert!(driver.exits.is_empty());
}

#[test]
fn pause_is_rejected_while_an_operation_is_suspended() {
    let mut vm = Driver::new(sequence_graph()).vm;
    vm.begin_tick(0.25).expect("tick");
    assert_eq!(vm.pause(), Err(VmError::Busy));
    assert_eq!(vm.resume(), Err(VmError::Busy));
    vm.cancel_operation().expect("cancel");
}

#[test]
fn stop_ends_a_paused_execution() {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.vm.pause().expect("pause");

    driver.stop(ExitCause::Cancelled);

    assert_eq!(driver.exits.len(), 1);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Stopped);
}

#[test]
fn repeat_policy_keeps_evaluating_after_the_root_completes() {
    let mut driver = Driver::new(terminal_state_graph());
    assert_eq!(driver.tick(), LayerStatus::Success);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    driver.take_trace();

    assert_eq!(driver.tick(), LayerStatus::Success);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
}

#[test]
fn finish_policy_runs_exit_once_and_stops_evaluating() {
    let mut driver = Driver::new(finish_on_completion(terminal_state_graph()));

    assert_eq!(driver.tick(), LayerStatus::Success);
    assert_eq!(
        driver.take_trace(),
        ["action:EnterDone", "state:0", "exit:ExitDone"]
    );
    assert_eq!(driver.vm.phase(), ExecutionPhase::Finished);
    assert_eq!(driver.vm.status(), LayerStatus::Success);

    assert_eq!(driver.tick(), LayerStatus::Success);
    assert!(driver.take_trace().is_empty());

    driver.reset();
    assert_eq!(driver.vm.phase(), ExecutionPhase::Active);
    assert_eq!(driver.tick(), LayerStatus::Success);
    assert_eq!(
        driver.take_trace(),
        ["action:EnterDone", "state:0", "exit:ExitDone"]
    );
}

#[test]
fn finish_policy_ends_an_activation_the_root_left_suspended() {
    let mut driver = Driver::new(finish_on_completion(guarded_graph()));
    driver.true_conditions = vec!["Allowed"];
    assert_eq!(driver.tick(), LayerStatus::Running);
    driver.take_trace();

    driver.true_conditions = Vec::new();
    assert_eq!(driver.tick(), LayerStatus::Failure);

    assert_eq!(driver.take_trace(), ["exited:Work:Preempted"]);
    assert_eq!(driver.vm.phase(), ExecutionPhase::Finished);
}

#[test]
fn guard_without_abort_keeps_one_activation_until_teardown() {
    let mut driver = Driver::new(guarded_graph());

    driver.true_conditions = vec!["Allowed"];
    driver.tick();
    driver.true_conditions = Vec::new();
    assert_eq!(driver.tick(), LayerStatus::Failure);
    assert!(driver.exits.is_empty());

    driver.true_conditions = vec!["Allowed"];
    driver.tick();
    assert_eq!(driver.tasks[0].1, driver.tasks[1].1);
    assert!(!driver.tasks[1].2);

    driver.stop(ExitCause::Cancelled);
    assert_eq!(driver.exits.len(), 1);
    assert_eq!(driver.exits[0].execution, driver.tasks[0].1);
}
