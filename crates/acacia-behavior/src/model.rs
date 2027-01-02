#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum LayerStatus {
    #[default]
    Running = 0,
    Success = 1,
    Failure = 2,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum ParallelPolicy {
    #[default]
    RequireOne = 0,
    RequireAll = 1,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AbortPolicy {
    #[default]
    None = 0,
    SelfOnly = 1,
    LowerPriority = 2,
    Both = 3,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum RootCompletion {
    #[default]
    Repeat = 0,
    Finish = 1,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum ExitCause {
    Completed = 0,
    Preempted = 1,
    Cancelled = 2,
    Disabled = 3,
    Reset = 4,
    Replaced = 5,
    OwnerLost = 6,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum ExecutionPhase {
    #[default]
    Active = 0,
    Stopped = 1,
    Finished = 2,
}

/// Who advances an execution. Only the owner of the clock can tick it.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum BehaviorClock {
    #[default]
    Manual = 0,
    Frame = 1,
    Fixed = 2,
}

/// What happens to the time that passes while an execution is paused.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum PausePolicy {
    #[default]
    Freeze = 0,
    CatchUp = 1,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum RegionKind {
    Fsm = 0,
    BehaviorTree = 1,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum LeafKind {
    Condition = 0,
    Task = 1,
    Action = 2,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
#[non_exhaustive]
pub enum BtNodeKind {
    Sequence = 0,
    Selector = 1,
    Parallel = 2,
    Invert = 3,
    Repeat = 4,
    Cooldown = 5,
    Timeout = 6,
    Guard = 7,
    Wait = 8,
    Task = 9,
    Condition = 10,
    Run = 11,
}
