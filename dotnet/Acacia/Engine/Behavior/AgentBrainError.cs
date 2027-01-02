namespace Acacia.Engine.Behavior;

/// <summary>Why an <see cref="AgentBrain"/> could not carry out an operation.</summary>
public enum AgentBrainError : byte
{
    /// <summary>No behavior graph is assigned.</summary>
    NoGraph = 0,

    /// <summary>The behavior graph asset could not be loaded.</summary>
    GraphUnavailable = 1,

    /// <summary>The brain cannot start an operation from one of its own callbacks.</summary>
    Dispatching = 2,

    /// <summary>The default target always means the behavior's owner.</summary>
    InvalidTarget = 3,

    /// <summary>Two task types of the brain share an identifier.</summary>
    DuplicateTaskType = 4,

    /// <summary>The graph does not fit the brain.</summary>
    Contract = 5,

    /// <summary>The time a tick covers is negative or not finite.</summary>
    InvalidDeltaTime = 6,

    /// <summary>The clock cannot tick at the interval.</summary>
    InvalidTickInterval = 7,

    /// <summary>Another clock owns the brain.</summary>
    WrongClock = 8,

    /// <summary>The brain already advanced in this step.</summary>
    AlreadyAdvanced = 9,

    /// <summary>The brain's execution is not active.</summary>
    NotActive = 10,

    /// <summary>The graph has no region of the name.</summary>
    UnknownRegion = 11,

    /// <summary>The region is not active.</summary>
    InactiveRegion = 12,

    /// <summary>The region is active more than once, so its name does not say which.</summary>
    AmbiguousRegion = 13,

    /// <summary>The region is not a state machine.</summary>
    RegionNotFsm = 14,

    /// <summary>The region has no state of the name.</summary>
    UnknownState = 15,

    /// <summary>The behavior runtime failed, which no script causes.</summary>
    Runtime = 16,
}
