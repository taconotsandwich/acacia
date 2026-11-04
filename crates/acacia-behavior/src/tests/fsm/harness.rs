use std::collections::HashMap;

use super::super::{
    FsmCompletion, FsmError, FsmRequest, FsmResponse, FsmRuntime, FsmStateChange, FsmTimerSnapshot,
};
use crate::{BehaviorGraph, FsmRegion, LayerStatus, RegionBody, StateId};

#[derive(Clone, Debug)]
pub(super) struct StateSpec {
    name: &'static str,
    on_enter: Vec<&'static str>,
    on_update: Vec<&'static str>,
    on_exit: Vec<&'static str>,
    body: Option<&'static str>,
    terminal: Option<LayerStatus>,
}

impl StateSpec {
    pub(super) fn new(name: &'static str) -> Self {
        Self {
            name,
            on_enter: Vec::new(),
            on_update: Vec::new(),
            on_exit: Vec::new(),
            body: None,
            terminal: None,
        }
    }

    pub(super) fn enter(mut self, actions: &[&'static str]) -> Self {
        self.on_enter = actions.to_vec();
        self
    }

    pub(super) fn update(mut self, actions: &[&'static str]) -> Self {
        self.on_update = actions.to_vec();
        self
    }

    pub(super) fn exit(mut self, actions: &[&'static str]) -> Self {
        self.on_exit = actions.to_vec();
        self
    }

    pub(super) fn body(mut self, body: &'static str) -> Self {
        self.body = Some(body);
        self
    }

    pub(super) fn terminal(mut self, status: LayerStatus) -> Self {
        self.terminal = Some(status);
        self
    }
}

#[derive(Clone, Debug)]
pub(super) struct TransitionSpec {
    from: &'static str,
    to: &'static str,
    priority: i32,
    delay: f32,
    condition: Option<&'static str>,
    guard: Option<&'static str>,
    on_status: Option<LayerStatus>,
}

impl TransitionSpec {
    pub(super) fn new(from: &'static str, to: &'static str) -> Self {
        Self {
            from,
            to,
            priority: 0,
            delay: 0.0,
            condition: None,
            guard: None,
            on_status: None,
        }
    }

    pub(super) fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub(super) fn delay(mut self, delay: f32) -> Self {
        self.delay = delay;
        self
    }

    pub(super) fn condition(mut self, condition: &'static str) -> Self {
        self.condition = Some(condition);
        self
    }

    pub(super) fn guard(mut self, guard: &'static str) -> Self {
        self.guard = Some(guard);
        self
    }

    pub(super) fn on_status(mut self, status: LayerStatus) -> Self {
        self.on_status = Some(status);
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Trace {
    Condition(String),
    Action(String),
    CreateBody(String),
    TickBody(String, f32),
    AbortBody(String),
    StateChange {
        from: Option<String>,
        to: String,
        priority: i32,
        forced: bool,
    },
    Complete(FsmCompletion),
}

pub(super) struct Harness {
    graph: BehaviorGraph,
    runtime: FsmRuntime,
    conditions: HashMap<String, bool>,
    body_statuses: Vec<LayerStatus>,
    trace: Vec<Trace>,
}

impl Harness {
    pub(super) fn new(
        initial: &'static str,
        states: &[StateSpec],
        transitions: &[TransitionSpec],
    ) -> Self {
        let graph = compile_graph(initial, states, transitions);
        let region = graph.root_region();
        let RegionBody::Fsm(definition) = graph.region(region).body() else {
            panic!("test root must be an FSM");
        };
        let runtime = FsmRuntime::new(region, definition);
        Self {
            graph,
            runtime,
            conditions: HashMap::new(),
            body_statuses: Vec::new(),
            trace: Vec::new(),
        }
    }

    pub(super) fn set_condition(&mut self, name: &str, value: bool) {
        self.conditions.insert(name.to_owned(), value);
    }

    pub(super) fn push_body_status(&mut self, status: LayerStatus) {
        self.body_statuses.push(status);
    }

    pub(super) fn tick(&mut self, delta_time: f32) -> FsmCompletion {
        let request = self.runtime.begin_tick(delta_time).expect("begin FSM tick");
        self.drive(request)
    }

    pub(super) fn begin_tick(&mut self, delta_time: f32) -> FsmRequest {
        self.runtime.begin_tick(delta_time).expect("begin FSM tick")
    }

    pub(super) fn cancel_operation(&mut self) -> Result<(), FsmError> {
        self.runtime.cancel_operation()
    }

    pub(super) fn force(&mut self, state: &str) -> FsmCompletion {
        let state = self.state_id(state);
        let request = self.runtime.force_state(state).expect("force FSM state");
        self.drive(request)
    }

    pub(super) fn abort(&mut self) -> FsmCompletion {
        let request = self.runtime.abort().expect("abort FSM");
        self.drive(request)
    }

    pub(super) fn reset(&mut self) -> FsmCompletion {
        let request = self.runtime.reset().expect("reset FSM");
        self.drive(request)
    }

    pub(super) fn current_state(&self) -> Option<&str> {
        self.runtime
            .current_state()
            .map(|state| self.definition().state(state).name())
    }

    pub(super) fn previous_state(&self) -> Option<&str> {
        self.runtime
            .previous_state()
            .map(|state| self.definition().state(state).name())
    }

    pub(super) fn active_body(&self) -> Option<&str> {
        self.runtime
            .active_body()
            .map(|region| self.graph.region(region).name())
    }

    pub(super) fn reported_status(&self) -> LayerStatus {
        self.runtime.reported_status()
    }

    pub(super) fn timer_snapshots(&self) -> Vec<FsmTimerSnapshot> {
        self.runtime.timer_snapshots()
    }

    pub(super) fn take_trace(&mut self) -> Vec<Trace> {
        std::mem::take(&mut self.trace)
    }

    fn drive(&mut self, mut request: FsmRequest) -> FsmCompletion {
        loop {
            let response = match request {
                FsmRequest::Condition(leaf) => {
                    let name = self.leaf_name(leaf.index()).to_owned();
                    let value = self.conditions.get(&name).copied().unwrap_or(false);
                    self.trace.push(Trace::Condition(name));
                    FsmResponse::Condition(value)
                }
                FsmRequest::Action(leaf) | FsmRequest::ExitAction(leaf) => {
                    let name = self.leaf_name(leaf.index()).to_owned();
                    self.trace.push(Trace::Action(name));
                    FsmResponse::ActionComplete
                }
                FsmRequest::StateEntered => FsmResponse::StateEntered,
                FsmRequest::CreateBody(region) => {
                    let name = self.graph.region(region).name().to_owned();
                    self.trace.push(Trace::CreateBody(name));
                    FsmResponse::BodyCreated
                }
                FsmRequest::TickBody { region, delta_time } => {
                    let name = self.graph.region(region).name().to_owned();
                    self.trace.push(Trace::TickBody(name, delta_time));
                    let status = if self.body_statuses.is_empty() {
                        LayerStatus::Running
                    } else {
                        self.body_statuses.remove(0)
                    };
                    FsmResponse::BodyTicked(status)
                }
                FsmRequest::AbortBody(region) => {
                    let name = self.graph.region(region).name().to_owned();
                    self.trace.push(Trace::AbortBody(name));
                    FsmResponse::BodyAborted
                }
                FsmRequest::DeliverStateChange(change) => {
                    self.trace_state_change(change);
                    FsmResponse::StateChangeDelivered
                }
                FsmRequest::Complete(completion) => {
                    self.trace.push(Trace::Complete(completion));
                    return completion;
                }
            };
            request = self.runtime.resume(response).expect("resume FSM request");
        }
    }

    fn trace_state_change(&mut self, change: FsmStateChange) {
        assert_eq!(change.region, self.runtime.region());
        let from = change
            .from
            .map(|state| self.definition().state(state).name().to_owned());
        let to = self.definition().state(change.to).name().to_owned();
        self.trace.push(Trace::StateChange {
            from,
            to,
            priority: change.priority,
            forced: change.forced,
        });
    }

    fn state_id(&self, name: &str) -> StateId {
        self.definition().state_id(name).expect("known test state")
    }

    fn definition(&self) -> &FsmRegion {
        let RegionBody::Fsm(definition) = self.graph.region(self.graph.root_region()).body() else {
            unreachable!("test root is always an FSM");
        };
        definition
    }

    fn leaf_name(&self, index: usize) -> &str {
        self.graph.required_leaves()[index].name()
    }
}

fn compile_graph(
    initial: &str,
    states: &[StateSpec],
    transitions: &[TransitionSpec],
) -> BehaviorGraph {
    let mut bodies = Vec::new();
    for body in states.iter().filter_map(|state| state.body) {
        if !bodies.contains(&body) {
            bodies.push(body);
        }
    }

    let mut bytes = b"ACBG".to_vec();
    write_u16(&mut bytes, 2);
    write_u16(&mut bytes, 0);
    write_optional_string(&mut bytes, None);
    write_string(&mut bytes, "Root");
    write_u32(&mut bytes, u32::try_from(1 + bodies.len()).unwrap());
    write_fsm_region(&mut bytes, "Root", initial, states, transitions);

    for body in bodies {
        write_fsm_region(&mut bytes, body, "Body", &[StateSpec::new("Body")], &[]);
    }

    BehaviorGraph::from_runtime_bytes(&bytes).expect("compile FSM test graph")
}

fn write_fsm_region(
    bytes: &mut Vec<u8>,
    name: &str,
    initial: &str,
    states: &[StateSpec],
    transitions: &[TransitionSpec],
) {
    write_string(bytes, name);
    bytes.push(0);
    write_optional_string(bytes, Some(initial));
    write_u32(bytes, u32::try_from(states.len()).unwrap());
    for state in states {
        write_string(bytes, state.name);
        write_string_list(bytes, &state.on_enter);
        write_string_list(bytes, &state.on_update);
        write_string_list(bytes, &state.on_exit);
        write_optional_string(bytes, state.body);
        write_optional_status(bytes, state.terminal);
    }

    write_u32(bytes, u32::try_from(transitions.len()).unwrap());
    for transition in transitions {
        write_string(bytes, transition.from);
        write_string(bytes, transition.to);
        write_i32(bytes, transition.priority);
        write_f32(bytes, transition.delay);
        write_optional_string(bytes, transition.condition);
        write_optional_string(bytes, transition.guard);
        write_optional_status(bytes, transition.on_status);
    }
}

fn write_string_list(bytes: &mut Vec<u8>, values: &[&str]) {
    write_u32(bytes, u32::try_from(values.len()).unwrap());
    for value in values {
        write_string(bytes, value);
    }
}

fn write_optional_string(bytes: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            bytes.push(1);
            write_string(bytes, value);
        }
        None => bytes.push(0),
    }
}

fn write_optional_status(bytes: &mut Vec<u8>, value: Option<LayerStatus>) {
    match value {
        Some(value) => {
            bytes.push(1);
            bytes.push(value as u8);
        }
        None => bytes.push(0),
    }
}

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    write_u32(bytes, u32::try_from(value.len()).unwrap());
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_i32(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}
