#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum LayerStatus {
    #[default]
    Running = 0,
    Success = 1,
    Failure = 2,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum ParallelPolicy {
    #[default]
    RequireOne = 0,
    RequireAll = 1,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum AbortPolicy {
    #[default]
    None = 0,
    SelfOnly = 1,
    LowerPriority = 2,
    Both = 3,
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
