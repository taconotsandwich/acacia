use crate::{
    BEHAVIOR_HISTORY_CAPACITY, BehaviorGraph, BehaviorHistoryEvent, BtNodeKind, ExitCause, LayerStatus, LeafKind,
    ParallelPolicy, VmError,
};

use super::driver::{Driver, sequence_graph};
use super::parallel_regions::{evaluate, regions_graph};

/// Grounded and Locomotion, both tasks activated.
fn started() -> Driver {
    let mut driver = Driver::new(regions_graph(ParallelPolicy::RequireAll));
    evaluate(&mut driver, &[]);
    evaluate(&mut driver, &[]);
    driver
}

fn condition(driver: &Driver, name: &str) -> u32 {
    driver
        .vm
        .inspect()
        .conditions
        .iter()
        .find(|condition| condition.name == name)
        .expect("a condition of the graph")
        .leaf
}

fn active_states(driver: &Driver) -> Vec<String> {
    driver
        .vm
        .inspect()
        .states
        .iter()
        .map(|state| format!("{}:{}", state.region, state.state))
        .collect()
}

fn line(event: &BehaviorHistoryEvent) -> String {
    match event {
        BehaviorHistoryEvent::TaskStarted { region, leaf } => format!("started {region} {leaf}"),
        BehaviorHistoryEvent::TaskExited {
            region,
            leaf,
            status,
            cause,
        } => format!("exited {region} {leaf} {status:?} {cause:?}"),
        BehaviorHistoryEvent::Transition {
            region,
            from,
            to,
            forced,
        } => format!("transition {region} {} {to} {forced}", from.as_deref().unwrap_or("-")),
        other => format!("{other:?}"),
    }
}

fn history_lines(driver: &Driver) -> Vec<String> {
    let history = driver.vm.inspect().history;
    history.iter().map(|entry| line(&entry.event)).collect()
}

#[test]
fn inspection_reports_both_state_machines_and_every_tree_under_run() {
    let driver = started();
    let inspection = driver.vm.inspect();

    assert_eq!(inspection.status, LayerStatus::Running);
    assert_eq!(active_states(&driver), ["Gameplay:Grounded", "Body:Locomotion"]);
    assert!(inspection.states.iter().all(|state| state.execution.is_some()));

    let running = inspection
        .tasks
        .iter()
        .map(|task| (task.leaf.as_str(), task.region.as_str(), task.execution))
        .collect::<Vec<_>>();
    assert_eq!(
        running,
        [
            ("GroundedTask", "GroundedTree", driver.execution_of("GroundedTask")),
            (
                "LocomotionTask",
                "LocomotionTree",
                driver.execution_of("LocomotionTask")
            ),
        ]
    );

    for tree in ["GroundedTree", "LocomotionTree"] {
        assert!(
            inspection.nodes.iter().any(|node| node.region == tree
                && node.kind == BtNodeKind::Task
                && node.status == LayerStatus::Running),
            "{tree} is missing from {:?}",
            inspection.nodes
        );
    }
    assert!(inspection.nodes.iter().any(|node| node.region == "Root"));
}

#[test]
fn a_graph_built_in_code_names_no_authored_source() {
    let inspection = started().vm.inspect();

    assert_eq!(inspection.source, None);
    assert!(inspection.states.iter().all(|state| state.source.is_none()));
    assert!(inspection.tasks.iter().all(|task| task.source.is_none()));
    assert!(inspection.nodes.iter().all(|node| node.source.is_none()));
    assert!(inspection.history.iter().all(|entry| entry.source.is_none()));
}

#[test]
fn history_tells_starts_transitions_and_exits_in_the_order_they_happened() {
    let mut driver = started();
    let before = driver.vm.inspect().history;
    assert_eq!(
        history_lines(&driver),
        [
            "transition Gameplay - Grounded false",
            "transition Body - Locomotion false",
            "started GroundedTree GroundedTask",
            "started LocomotionTree LocomotionTask",
        ]
    );
    assert!(before.windows(2).all(|pair| pair[0].sequence < pair[1].sequence));

    evaluate(&mut driver, &["AttackPressed"]);
    evaluate(&mut driver, &[]);

    let lines = history_lines(&driver);
    assert_eq!(
        lines[before.len()..],
        [
            "exited GroundedTree GroundedTask Running Preempted",
            "transition Gameplay Grounded Attacking false",
            "started AttackingTree AttackingTask",
        ]
    );
    let history = driver.vm.inspect().history;
    let started = history.last().expect("the attack started");
    assert_eq!(started.execution, Some(driver.execution_of("AttackingTask")));
}

#[test]
fn history_forgets_the_oldest_events_past_its_capacity() {
    let mut driver = started();
    for _ in 0..BEHAVIOR_HISTORY_CAPACITY {
        evaluate(&mut driver, &["AttackPressed"]);
        evaluate(&mut driver, &["AttackFinished"]);
    }

    let history = driver.vm.inspect().history;
    assert_eq!(history.len(), BEHAVIOR_HISTORY_CAPACITY);
    let oldest = history[0].sequence;
    assert!(oldest > 0, "nothing was forgotten");
    for (offset, entry) in history.iter().enumerate() {
        assert_eq!(entry.sequence, oldest + offset as u64);
    }
}

#[test]
fn history_records_teardown_and_reset() {
    let mut driver = started();
    driver.stop(ExitCause::Disabled);

    let lines = history_lines(&driver);
    assert!(lines.contains(&"exited GroundedTree GroundedTask Running Disabled".to_owned()));
    assert!(lines.contains(&"exited LocomotionTree LocomotionTask Running Disabled".to_owned()));
    assert_eq!(lines.last().map(String::as_str), Some("Stopped(Disabled)"));

    let mut driver = started();
    driver.reset();
    let lines = history_lines(&driver);
    assert!(lines.contains(&"exited GroundedTree GroundedTask Running Reset".to_owned()));
    assert_eq!(lines.last().map(String::as_str), Some("Reset"));
}

#[test]
fn history_keeps_naming_the_elements_of_a_replaced_graph() {
    let mut driver = started();
    let replacement = BehaviorGraph::from_runtime_bytes(&sequence_graph()).expect("replacement graph");
    let first = driver.vm.begin_swap(replacement, false).expect("the graph is replaced");
    driver.pump(first);

    let lines = history_lines(&driver);
    assert!(lines.contains(&"started GroundedTree GroundedTask".to_owned()));
    assert_eq!(lines.last().map(String::as_str), Some("Replaced"));
    assert!(
        driver
            .vm
            .inspect()
            .states
            .iter()
            .all(|state| state.region != "Gameplay")
    );
}

#[test]
fn a_forced_condition_answers_in_place_of_managed_code() {
    let mut driver = started();
    let pivot = condition(&driver, "BodyPivot");
    driver
        .vm
        .force_condition(pivot, Some(true))
        .expect("BodyPivot is a condition");
    let inspected = driver.vm.inspect().conditions;
    assert_eq!(
        inspected
            .iter()
            .find(|condition| condition.leaf == pivot)
            .and_then(|condition| condition.forced),
        Some(true)
    );

    evaluate(&mut driver, &[]);

    assert_eq!(active_states(&driver), ["Gameplay:Grounded", "Body:Pivot"]);
}

#[test]
fn forcing_false_holds_a_condition_down_until_it_is_handed_back() {
    let mut driver = started();
    let pivot = condition(&driver, "BodyPivot");
    driver.vm.force_condition(pivot, Some(false)).expect("force");

    evaluate(&mut driver, &["BodyPivot"]);
    assert_eq!(active_states(&driver), ["Gameplay:Grounded", "Body:Locomotion"]);

    driver.vm.force_condition(pivot, None).expect("hand back");
    evaluate(&mut driver, &["BodyPivot"]);
    assert_eq!(active_states(&driver), ["Gameplay:Grounded", "Body:Pivot"]);
}

#[test]
fn only_a_condition_can_be_forced() {
    let mut driver = started();
    let task = driver
        .vm
        .graph()
        .required_leaves()
        .iter()
        .position(|leaf| leaf.kind() == LeafKind::Task)
        .expect("the graph has a task") as u32;

    assert!(matches!(
        driver.vm.force_condition(task, Some(true)),
        Err(VmError::NotACondition(leaf)) if leaf == task
    ));
    assert!(matches!(
        driver.vm.force_condition(u32::MAX, Some(true)),
        Err(VmError::NotACondition(u32::MAX))
    ));
}

#[test]
fn a_reset_keeps_forced_conditions_and_a_replacement_forgets_them() {
    let mut driver = started();
    let pivot = condition(&driver, "BodyPivot");
    driver.vm.force_condition(pivot, Some(true)).expect("force");

    driver.reset();
    assert!(
        driver
            .vm
            .inspect()
            .conditions
            .iter()
            .any(|condition| condition.forced == Some(true))
    );

    let replacement =
        BehaviorGraph::from_runtime_bytes(&regions_graph(ParallelPolicy::RequireAll)).expect("replacement graph");
    let first = driver.vm.begin_swap(replacement, false).expect("the graph is replaced");
    driver.pump(first);
    assert!(
        driver
            .vm
            .inspect()
            .conditions
            .iter()
            .all(|condition| condition.forced.is_none())
    );
}

#[test]
fn zero_delay_transitions_do_not_report_active_delays() {
    let driver = started();
    assert!(driver.vm.capture_snapshot().active_delays().is_empty());
}

#[test]
fn inspection_reports_active_task_node_paths() {
    let mut driver = Driver::new(sequence_graph());
    driver.succeeding_tasks.push("First");
    driver.tick();

    let inspection = driver.vm.inspect();
    assert_eq!(inspection.tasks.len(), 1);
    assert_eq!(inspection.tasks[0].region, "Root");
    assert_eq!(inspection.tasks[0].leaf, "Second");
    assert_eq!(inspection.tasks[0].path, "0/1");
}
