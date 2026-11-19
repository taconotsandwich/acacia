use super::{FsmCompletion, FsmError, FsmRequest, FsmResponse, FsmStateChange, FsmTimerSnapshot};
use crate::{FsmRegion, LayerStatus, LeafId, RegionId, StateId};

#[derive(Clone, Debug)]
pub(crate) struct FsmRuntime {
    region: RegionId,
    definition: FsmRegion,
    state_transitions: Vec<Vec<usize>>,
    any_state_transitions: Vec<usize>,
    timers: Vec<f32>,
    current_state: Option<StateId>,
    previous_state: Option<StateId>,
    active_body: Option<RegionId>,
    body_status: LayerStatus,
    reported_status: LayerStatus,
    exited: bool,
    operation: Option<Operation>,
    pending: Option<Pending>,
    steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Tick,
    ForceState,
    Abort,
    Reset,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    TickBody {
        region: RegionId,
        delta_time: f32,
    },
    Evaluate(EvaluationCursor),
    Guard {
        leaf: LeafId,
        transition: usize,
        next: EvaluationCursor,
    },
    AbortBody(RegionId),
    Action(LeafId),
    ExitAction(LeafId),
    CommitState(StateChange),
    CreateBody(RegionId),
    DeliverStateChange(StateChange),
    Reset,
    Complete,
}

#[derive(Clone, Copy, Debug)]
enum Pending {
    Condition {
        transition: usize,
        next: EvaluationCursor,
    },
    Guard {
        transition: usize,
        next: EvaluationCursor,
    },
    Action,
    StateEntered,
    CreateBody(RegionId),
    TickBody(RegionId),
    AbortBody(RegionId),
    StateChange,
}

impl Pending {
    fn accepts(self, response: FsmResponse) -> bool {
        matches!(
            (self, response),
            (
                Self::Condition { .. } | Self::Guard { .. },
                FsmResponse::Condition(_)
            ) | (Self::Action, FsmResponse::ActionComplete)
                | (Self::StateEntered, FsmResponse::StateEntered)
                | (Self::CreateBody(_), FsmResponse::BodyCreated)
                | (Self::TickBody(_), FsmResponse::BodyTicked(_))
                | (Self::AbortBody(_), FsmResponse::BodyAborted)
                | (Self::StateChange, FsmResponse::StateChangeDelivered)
        )
    }
}

#[derive(Clone, Copy, Debug)]
struct StateChange {
    from: Option<StateId>,
    to: StateId,
    priority: i32,
    forced: bool,
}

#[derive(Clone, Copy, Debug)]
struct EvaluationCursor {
    bucket: TransitionBucket,
    position: usize,
}

impl EvaluationCursor {
    const fn state() -> Self {
        Self {
            bucket: TransitionBucket::State,
            position: 0,
        }
    }

    const fn any_state() -> Self {
        Self {
            bucket: TransitionBucket::AnyState,
            position: 0,
        }
    }

    const fn next(self) -> Self {
        Self {
            bucket: self.bucket,
            position: self.position + 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TransitionBucket {
    State,
    AnyState,
}

impl FsmRuntime {
    pub(crate) fn new(region: RegionId, definition: &FsmRegion) -> Self {
        let transitions = definition.transitions();
        let mut state_transitions = vec![Vec::new(); definition.states().len()];
        let mut any_state_transitions = Vec::new();

        for (index, transition) in transitions.iter().enumerate() {
            match transition.from() {
                Some(state) => state_transitions[state.index()].push(index),
                None => any_state_transitions.push(index),
            }
        }

        for bucket in &mut state_transitions {
            bucket.sort_by_key(|index| (transitions[*index].priority(), *index));
        }
        any_state_transitions.sort_by_key(|index| (transitions[*index].priority(), *index));

        Self {
            region,
            definition: definition.clone(),
            state_transitions,
            any_state_transitions,
            timers: vec![0.0; transitions.len()],
            current_state: None,
            previous_state: None,
            active_body: None,
            body_status: LayerStatus::Running,
            reported_status: LayerStatus::Running,
            exited: false,
            operation: None,
            pending: None,
            steps: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn region(&self) -> RegionId {
        self.region
    }

    pub(crate) fn current_state(&self) -> Option<StateId> {
        self.current_state
    }

    pub(crate) fn previous_state(&self) -> Option<StateId> {
        self.previous_state
    }

    #[cfg(test)]
    pub(crate) fn active_body(&self) -> Option<RegionId> {
        self.active_body
    }

    #[cfg(test)]
    pub(crate) fn reported_status(&self) -> LayerStatus {
        self.reported_status
    }

    pub(crate) fn timer_snapshots(&self) -> Vec<FsmTimerSnapshot> {
        if self.current_state.is_none() {
            return Vec::new();
        }

        self.definition
            .transitions()
            .iter()
            .enumerate()
            .filter_map(|(declaration_index, transition)| {
                let elapsed = self.timers[declaration_index];
                (transition.delay() > 0.0 && elapsed > 0.0).then_some(FsmTimerSnapshot {
                    region: self.region,
                    declaration_index,
                    from: transition.from(),
                    to: transition.to(),
                    elapsed,
                    delay: transition.delay(),
                })
            })
            .collect()
    }

    pub(crate) fn begin_tick(&mut self, delta_time: f32) -> Result<FsmRequest, FsmError> {
        if !delta_time.is_finite() || delta_time < 0.0 {
            return Err(FsmError::InvalidDeltaTime);
        }
        self.start(Operation::Tick)?;

        if self.current_state.is_none() {
            self.schedule_state_change(StateChange {
                from: None,
                to: self.definition.initial_state(),
                priority: 0,
                forced: false,
            });
        } else {
            for timer in &mut self.timers {
                *timer += delta_time;
            }
            self.steps.push(Step::Complete);
            self.steps.push(Step::Evaluate(EvaluationCursor::state()));
            if let Some(region) = self.active_body {
                self.steps.push(Step::TickBody { region, delta_time });
            }
        }

        self.drive()
    }

    pub(crate) fn resume(&mut self, response: FsmResponse) -> Result<FsmRequest, FsmError> {
        let pending = self.pending.ok_or(FsmError::NotWaiting)?;
        if !pending.accepts(response) {
            return Err(FsmError::UnexpectedResponse);
        }
        self.pending = None;

        match (pending, response) {
            (Pending::Condition { transition, next }, FsmResponse::Condition(passed)) => {
                if passed {
                    self.after_positive_condition(transition, next);
                } else {
                    self.timers[transition] = 0.0;
                    self.steps.push(Step::Evaluate(next));
                }
            }
            (Pending::Guard { transition, next }, FsmResponse::Condition(passed)) => {
                if passed {
                    self.schedule_transition(transition);
                } else {
                    self.timers[transition] = 0.0;
                    self.steps.push(Step::Evaluate(next));
                }
            }
            (Pending::Action, FsmResponse::ActionComplete)
            | (Pending::StateEntered, FsmResponse::StateEntered) => {}
            (Pending::CreateBody(region), FsmResponse::BodyCreated) => {
                self.active_body = Some(region);
                self.body_status = LayerStatus::Running;
            }
            (Pending::TickBody(region), FsmResponse::BodyTicked(status)) => {
                debug_assert_eq!(self.active_body, Some(region));
                self.body_status = status;
            }
            (Pending::AbortBody(region), FsmResponse::BodyAborted) => {
                debug_assert_eq!(self.active_body, Some(region));
                self.active_body = None;
                self.body_status = LayerStatus::Running;
            }
            (Pending::StateChange, FsmResponse::StateChangeDelivered) => {}
            _ => unreachable!("response kind was checked before dispatch"),
        }

        self.drive()
    }

    pub(crate) fn cancel_operation(&mut self) -> Result<(), FsmError> {
        if self.operation.take().is_none() {
            return Err(FsmError::NoOperation);
        }
        self.pending = None;
        self.steps.clear();
        Ok(())
    }

    pub(crate) fn force_state(&mut self, state: StateId) -> Result<FsmRequest, FsmError> {
        if state.index() >= self.definition.states().len() {
            return Err(FsmError::UnknownState(state.index()));
        }
        self.start(Operation::ForceState)?;
        self.schedule_state_change(StateChange {
            from: self.current_state,
            to: state,
            priority: 0,
            forced: true,
        });
        self.drive()
    }

    pub(crate) fn abort(&mut self) -> Result<FsmRequest, FsmError> {
        self.start(Operation::Abort)?;
        self.steps.push(Step::Complete);
        self.schedule_exit(self.current_state);
        self.drive()
    }

    pub(crate) fn reset(&mut self) -> Result<FsmRequest, FsmError> {
        self.start(Operation::Reset)?;
        self.steps.push(Step::Complete);
        self.steps.push(Step::Reset);
        self.schedule_exit(self.current_state);
        self.drive()
    }

    fn start(&mut self, operation: Operation) -> Result<(), FsmError> {
        if self.operation.is_some() || self.pending.is_some() || !self.steps.is_empty() {
            return Err(FsmError::Busy);
        }
        self.operation = Some(operation);
        Ok(())
    }

    fn drive(&mut self) -> Result<FsmRequest, FsmError> {
        loop {
            let step = self
                .steps
                .pop()
                .expect("active FSM operation lost its continuation");
            match step {
                Step::TickBody { region, delta_time } => {
                    return Ok(self.issue(
                        Pending::TickBody(region),
                        FsmRequest::TickBody { region, delta_time },
                    ));
                }
                Step::Evaluate(cursor) => {
                    if let Some(request) = self.evaluate(cursor) {
                        return Ok(request);
                    }
                }
                Step::Guard {
                    leaf,
                    transition,
                    next,
                } => {
                    return Ok(self.issue(
                        Pending::Guard { transition, next },
                        FsmRequest::Condition(leaf),
                    ));
                }
                Step::AbortBody(region) => {
                    return Ok(
                        self.issue(Pending::AbortBody(region), FsmRequest::AbortBody(region))
                    );
                }
                Step::Action(leaf) => {
                    return Ok(self.issue(Pending::Action, FsmRequest::Action(leaf)));
                }
                Step::ExitAction(leaf) => {
                    return Ok(self.issue(Pending::Action, FsmRequest::ExitAction(leaf)));
                }
                Step::CommitState(change) => {
                    self.commit_state(change);
                    return Ok(self.issue(Pending::StateEntered, FsmRequest::StateEntered));
                }
                Step::CreateBody(region) => {
                    return Ok(
                        self.issue(Pending::CreateBody(region), FsmRequest::CreateBody(region))
                    );
                }
                Step::DeliverStateChange(change) => {
                    let request = FsmRequest::DeliverStateChange(FsmStateChange {
                        region: self.region,
                        from: change.from,
                        to: change.to,
                        priority: change.priority,
                        forced: change.forced,
                    });
                    return Ok(self.issue(Pending::StateChange, request));
                }
                Step::Reset => self.reset_fields(),
                Step::Complete => return Ok(self.complete()),
            }
        }
    }

    fn issue(&mut self, pending: Pending, request: FsmRequest) -> FsmRequest {
        debug_assert!(self.pending.is_none());
        self.pending = Some(pending);
        request
    }

    fn evaluate(&mut self, cursor: EvaluationCursor) -> Option<FsmRequest> {
        let Some(transition_index) = self.transition_at(cursor) else {
            match cursor.bucket {
                TransitionBucket::State => self
                    .steps
                    .push(Step::Evaluate(EvaluationCursor::any_state())),
                TransitionBucket::AnyState => self.schedule_update_actions(),
            }
            return None;
        };

        let next = cursor.next();
        let transition = &self.definition.transitions()[transition_index];
        let to = transition.to();
        let on_status = transition.on_status();
        let condition = transition.condition();

        if cursor.bucket == TransitionBucket::AnyState && self.current_state == Some(to) {
            self.steps.push(Step::Evaluate(next));
            return None;
        }

        if let Some(status) = on_status {
            if self.active_body.is_some() && self.body_status == status {
                self.schedule_transition(transition_index);
            } else {
                self.steps.push(Step::Evaluate(next));
            }
            return None;
        }

        if let Some(leaf) = condition {
            return Some(self.issue(
                Pending::Condition {
                    transition: transition_index,
                    next,
                },
                FsmRequest::Condition(leaf),
            ));
        }

        self.after_positive_condition(transition_index, next);
        None
    }

    fn transition_at(&self, cursor: EvaluationCursor) -> Option<usize> {
        match cursor.bucket {
            TransitionBucket::State => {
                let state = self.current_state.expect("initialized FSM has a state");
                self.state_transitions[state.index()]
                    .get(cursor.position)
                    .copied()
            }
            TransitionBucket::AnyState => self.any_state_transitions.get(cursor.position).copied(),
        }
    }

    fn after_positive_condition(&mut self, transition_index: usize, next: EvaluationCursor) {
        let transition = &self.definition.transitions()[transition_index];
        let delay = transition.delay();
        let guard = transition.guard();

        if delay <= 0.0 {
            self.schedule_transition(transition_index);
        } else if self.timers[transition_index] < delay {
            self.steps.push(Step::Evaluate(next));
        } else if let Some(leaf) = guard {
            self.steps.push(Step::Guard {
                leaf,
                transition: transition_index,
                next,
            });
        } else {
            self.schedule_transition(transition_index);
        }
    }

    fn schedule_transition(&mut self, transition_index: usize) {
        let transition = &self.definition.transitions()[transition_index];
        let to = transition.to();
        let priority = transition.priority();
        self.schedule_state_change(StateChange {
            from: self.current_state,
            to,
            priority,
            forced: false,
        });
    }

    fn schedule_state_change(&mut self, change: StateChange) {
        self.steps.clear();
        self.steps.push(Step::Complete);
        self.steps.push(Step::DeliverStateChange(change));

        let enter_actions = self.definition.state(change.to).on_enter().to_vec();
        self.push_actions(&enter_actions);
        if let Some(region) = self.definition.state(change.to).body() {
            self.steps.push(Step::CreateBody(region));
        }

        self.steps.push(Step::CommitState(change));
        self.schedule_exit(change.from);
    }

    fn schedule_exit(&mut self, state: Option<StateId>) {
        if let Some(state) = state.filter(|_| !self.exited) {
            self.exited = true;
            for leaf in self.definition.state(state).on_exit().to_vec().iter().rev() {
                self.steps.push(Step::ExitAction(*leaf));
            }
        }
        if let Some(region) = self.active_body {
            self.steps.push(Step::AbortBody(region));
        }
    }

    fn schedule_update_actions(&mut self) {
        let state = self.current_state.expect("initialized FSM has a state");
        let actions = self.definition.state(state).on_update().to_vec();
        self.push_actions(&actions);
    }

    fn push_actions(&mut self, actions: &[LeafId]) {
        for leaf in actions.iter().rev() {
            self.steps.push(Step::Action(*leaf));
        }
    }

    fn commit_state(&mut self, change: StateChange) {
        debug_assert_eq!(self.current_state, change.from);
        debug_assert!(self.active_body.is_none());
        self.previous_state = change.from;
        self.current_state = Some(change.to);
        self.body_status = LayerStatus::Running;
        self.exited = false;
        self.reset_timers();
    }

    fn reset_fields(&mut self) {
        debug_assert!(self.active_body.is_none());
        self.current_state = None;
        self.previous_state = None;
        self.body_status = LayerStatus::Running;
        self.reported_status = LayerStatus::Running;
        self.exited = false;
        self.reset_timers();
    }

    fn reset_timers(&mut self) {
        self.timers.fill(0.0);
    }

    fn complete(&mut self) -> FsmRequest {
        debug_assert!(self.pending.is_none());
        debug_assert!(self.steps.is_empty());
        let operation = self
            .operation
            .take()
            .expect("active FSM operation has no operation kind");
        let completion = match operation {
            Operation::Tick => {
                let status = self.current_reported_status();
                self.reported_status = status;
                FsmCompletion::Tick(status)
            }
            Operation::ForceState => FsmCompletion::ForceState,
            Operation::Abort => FsmCompletion::Abort,
            Operation::Reset => FsmCompletion::Reset,
        };
        FsmRequest::Complete(completion)
    }

    fn current_reported_status(&self) -> LayerStatus {
        self.current_state
            .and_then(|state| self.definition.state(state).terminal())
            .unwrap_or(LayerStatus::Running)
    }
}
