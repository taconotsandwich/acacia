use crate::{BtNodeKind, LayerStatus};

#[derive(Clone, Debug, PartialEq)]
pub struct BtNodeStatus {
    path: String,
    kind: BtNodeKind,
    status: LayerStatus,
}

impl BtNodeStatus {
    pub fn new(path: String, kind: BtNodeKind, status: LayerStatus) -> Self {
        Self { path, kind, status }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn kind(&self) -> BtNodeKind {
        self.kind
    }

    pub fn status(&self) -> LayerStatus {
        self.status
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveDelayTimer {
    region: String,
    from_state: String,
    to_state: String,
    elapsed: f32,
    delay: f32,
}

impl ActiveDelayTimer {
    pub fn new(
        region: String,
        from_state: String,
        to_state: String,
        elapsed: f32,
        delay: f32,
    ) -> Self {
        Self {
            region,
            from_state,
            to_state,
            elapsed,
            delay,
        }
    }

    pub fn region(&self) -> &str {
        &self.region
    }

    pub fn from_state(&self) -> &str {
        &self.from_state
    }

    pub fn to_state(&self) -> &str {
        &self.to_state
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    pub fn delay(&self) -> f32 {
        self.delay
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BehaviorSnapshot {
    current_state: Option<String>,
    previous_state: Option<String>,
    status: LayerStatus,
    active_path: Vec<String>,
    node_statuses: Vec<BtNodeStatus>,
    active_delays: Vec<ActiveDelayTimer>,
}

impl BehaviorSnapshot {
    pub fn new(
        current_state: Option<String>,
        previous_state: Option<String>,
        status: LayerStatus,
        active_path: Vec<String>,
        node_statuses: Vec<BtNodeStatus>,
        active_delays: Vec<ActiveDelayTimer>,
    ) -> Self {
        Self {
            current_state,
            previous_state,
            status,
            active_path,
            node_statuses,
            active_delays,
        }
    }

    pub fn current_state(&self) -> Option<&str> {
        self.current_state.as_deref()
    }

    pub fn previous_state(&self) -> Option<&str> {
        self.previous_state.as_deref()
    }

    pub fn status(&self) -> LayerStatus {
        self.status
    }

    pub fn active_path(&self) -> &[String] {
        &self.active_path
    }

    pub fn node_statuses(&self) -> &[BtNodeStatus] {
        &self.node_statuses
    }

    pub fn active_delays(&self) -> &[ActiveDelayTimer] {
        &self.active_delays
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StateChange {
    region: String,
    from_state: Option<String>,
    to_state: String,
    priority: i32,
    forced: bool,
}

impl StateChange {
    pub fn new(
        region: String,
        from_state: Option<String>,
        to_state: String,
        priority: i32,
        forced: bool,
    ) -> Self {
        Self {
            region,
            from_state,
            to_state,
            priority,
            forced,
        }
    }

    pub fn region(&self) -> &str {
        &self.region
    }

    pub fn from_state(&self) -> Option<&str> {
        self.from_state.as_deref()
    }

    pub fn to_state(&self) -> &str {
        &self.to_state
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn forced(&self) -> bool {
        self.forced
    }
}
