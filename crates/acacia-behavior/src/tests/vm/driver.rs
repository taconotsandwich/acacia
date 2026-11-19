use crate::{
    BehaviorClock, BehaviorGraph, BehaviorVm, BtNodeKind, ExecutionId, ExitCause, LayerStatus,
    LeafKind, LeafResult, RootCompletion, TaskExit, VmFeedback, VmYield,
};

use super::{
    header, write_f32, write_i32, write_node, write_optional_status, write_optional_string,
    write_string, write_u32,
};

/// Answers every yield of an operation and writes what happened as readable lines.
pub(super) struct Driver {
    pub(super) vm: BehaviorVm,
    pub(super) true_conditions: Vec<&'static str>,
    pub(super) succeeding_tasks: Vec<&'static str>,
    pub(super) failing_tasks: Vec<&'static str>,
    pub(super) trace: Vec<String>,
    pub(super) exits: Vec<TaskExit>,
    pub(super) tasks: Vec<(String, ExecutionId, bool)>,
    pub(super) task_deltas: Vec<f32>,
    pub(super) states: Vec<ExecutionId>,
    pub(super) feedback: Vec<VmFeedback>,
}

impl Driver {
    pub(super) fn new(bytes: Vec<u8>) -> Self {
        Self {
            vm: BehaviorVm::new(BehaviorGraph::from_runtime_bytes(&bytes).expect("test graph")),
            true_conditions: Vec::new(),
            succeeding_tasks: Vec::new(),
            failing_tasks: Vec::new(),
            trace: Vec::new(),
            exits: Vec::new(),
            tasks: Vec::new(),
            task_deltas: Vec::new(),
            states: Vec::new(),
            feedback: Vec::new(),
        }
    }

    pub(super) fn name(&self, index: u32) -> String {
        self.vm.graph().required_leaves()[index as usize]
            .name()
            .to_owned()
    }

    pub(super) fn pump(&mut self, mut yielded: VmYield) -> LayerStatus {
        loop {
            yielded = match yielded {
                VmYield::Complete(status) => return status,
                VmYield::StateChanged(change) => {
                    self.states.push(change.execution);
                    self.trace.push(format!("state:{}", change.to.index()));
                    self.vm.continue_event().expect("state change delivered")
                }
                VmYield::TaskExited(exit) => {
                    let name = self.name(exit.index);
                    self.trace.push(format!("exited:{name}:{:?}", exit.cause));
                    self.exits.push(exit);
                    self.vm.continue_event().expect("task exit delivered")
                }
                VmYield::Feedback(feedback) => {
                    self.trace
                        .push(format!("feedback:{}", feedback.outcome.value));
                    self.feedback.push(feedback);
                    self.vm.continue_event().expect("feedback delivered")
                }
                VmYield::Leaf(request) => {
                    let name = self.name(request.index);
                    let result = match request.kind {
                        LeafKind::Condition => {
                            LeafResult::Condition(self.true_conditions.contains(&name.as_str()))
                        }
                        LeafKind::Action => {
                            let prefix = if request.exit_action {
                                "exit"
                            } else {
                                "action"
                            };
                            self.trace.push(format!("{prefix}:{name}"));
                            LeafResult::Action
                        }
                        LeafKind::Task => {
                            self.trace.push(format!("task:{name}"));
                            let execution = request.execution.expect("task execution");
                            self.tasks
                                .push((name.clone(), execution, request.just_entered));
                            self.task_deltas.push(self.vm.evaluation_delta());
                            LeafResult::Task(if self.failing_tasks.contains(&name.as_str()) {
                                LayerStatus::Failure
                            } else if self.succeeding_tasks.contains(&name.as_str()) {
                                LayerStatus::Success
                            } else {
                                LayerStatus::Running
                            })
                        }
                    };
                    self.vm.submit(result).expect("leaf result accepted")
                }
            };
        }
    }

    pub(super) fn tick(&mut self) -> LayerStatus {
        let first = self.vm.begin_tick(0.25).expect("tick begins");
        self.pump(first)
    }

    pub(super) fn step(&mut self, clock: BehaviorClock, step: u64, delta_time: f32) -> LayerStatus {
        let first = self
            .vm
            .begin_step(clock, step, delta_time)
            .expect("step begins");
        self.pump(first)
    }

    pub(super) fn stop(&mut self, cause: ExitCause) -> LayerStatus {
        let first = self.vm.begin_stop(cause).expect("stop begins");
        self.pump(first)
    }

    pub(super) fn reset(&mut self) -> LayerStatus {
        let first = self.vm.begin_reset().expect("reset begins");
        self.pump(first)
    }

    pub(super) fn take_trace(&mut self) -> Vec<String> {
        std::mem::take(&mut self.trace)
    }

    pub(super) fn execution_of(&self, task: &str) -> ExecutionId {
        self.tasks
            .iter()
            .rev()
            .find(|(name, ..)| name == task)
            .expect("task ran")
            .1
    }
}

pub(super) fn started_nested() -> Driver {
    let mut driver = Driver::new(nested_graph());
    driver.tick();
    driver.tick();
    driver.tick();
    driver.take_trace();
    driver
}

pub(super) fn finish_on_completion(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes[6] = RootCompletion::Finish as u8;
    bytes
}

pub(super) fn write_actions(bytes: &mut Vec<u8>, actions: &[&str]) {
    write_u32(bytes, actions.len() as u32);
    for action in actions {
        write_string(bytes, action);
    }
}

pub(super) fn write_state(
    bytes: &mut Vec<u8>,
    name: &str,
    enter: &[&str],
    exit: &[&str],
    body: Option<&str>,
    terminal: Option<LayerStatus>,
) {
    write_string(bytes, name);
    write_actions(bytes, enter);
    write_actions(bytes, &[]);
    write_actions(bytes, exit);
    write_optional_string(bytes, body);
    write_optional_status(bytes, terminal);
}

pub(super) fn write_transition(
    bytes: &mut Vec<u8>,
    from: &str,
    to: &str,
    delay: f32,
    condition: Option<&str>,
) {
    write_string(bytes, from);
    write_string(bytes, to);
    write_i32(bytes, 0);
    write_f32(bytes, delay);
    write_optional_string(bytes, condition);
    write_optional_string(bytes, None);
    write_optional_status(bytes, None);
}

/// Root FSM -> Attack { Tree: Parallel(Outer, Run Nested) } -> Nested FSM { InnerTree: Inner }.
pub(super) fn nested_graph() -> Vec<u8> {
    let mut bytes = header("Root", 4);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Attack"));
    write_u32(&mut bytes, 2);
    write_state(
        &mut bytes,
        "Attack",
        &["EnterAttack"],
        &["ExitAttack"],
        Some("Tree"),
        None,
    );
    write_state(&mut bytes, "Idle", &[], &[], None, None);
    write_u32(&mut bytes, 2);
    write_transition(&mut bytes, "Attack", "Idle", 0.0, Some("ToIdle"));
    write_transition(&mut bytes, "Idle", "Attack", 0.0, Some("ToAttack"));

    write_string(&mut bytes, "Tree");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Parallel, None, 2);
    write_node(&mut bytes, BtNodeKind::Task, Some("Outer"), 0);
    write_node(&mut bytes, BtNodeKind::Run, Some("Nested"), 0);

    write_string(&mut bytes, "Nested");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Inner"));
    write_u32(&mut bytes, 1);
    write_state(
        &mut bytes,
        "Inner",
        &[],
        &["ExitInner"],
        Some("InnerTree"),
        None,
    );
    write_u32(&mut bytes, 0);

    write_string(&mut bytes, "InnerTree");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Task, Some("Inner"), 0);
    bytes
}

pub(super) fn sequence_graph() -> Vec<u8> {
    let mut bytes = header("Root", 1);
    write_string(&mut bytes, "Root");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Sequence, None, 2);
    write_node(&mut bytes, BtNodeKind::Task, Some("First"), 0);
    write_node(&mut bytes, BtNodeKind::Task, Some("Second"), 0);
    bytes
}

pub(super) fn terminal_state_graph() -> Vec<u8> {
    let mut bytes = header("Root", 1);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Done"));
    write_u32(&mut bytes, 1);
    write_state(
        &mut bytes,
        "Done",
        &["EnterDone"],
        &["ExitDone"],
        None,
        Some(LayerStatus::Success),
    );
    write_u32(&mut bytes, 0);
    bytes
}

pub(super) fn guarded_graph() -> Vec<u8> {
    let mut bytes = header("Root", 1);
    write_string(&mut bytes, "Root");
    bytes.push(1);
    write_node(&mut bytes, BtNodeKind::Guard, Some("Allowed"), 1);
    write_node(&mut bytes, BtNodeKind::Task, Some("Work"), 0);
    bytes
}

pub(super) fn delayed_graph() -> Vec<u8> {
    let mut bytes = header("Root", 1);
    write_string(&mut bytes, "Root");
    bytes.push(0);
    write_optional_string(&mut bytes, Some("Wait"));
    write_u32(&mut bytes, 2);
    write_state(&mut bytes, "Wait", &[], &[], None, None);
    write_state(&mut bytes, "Next", &[], &[], None, None);
    write_u32(&mut bytes, 1);
    write_transition(&mut bytes, "Wait", "Next", 1.0, None);
    bytes
}
