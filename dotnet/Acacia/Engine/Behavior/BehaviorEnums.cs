
#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>The completion status a region or behavior-tree node reports to its parent layer.</summary>
public enum LayerStatus
{
    /// <summary>The layer is still executing and has not yet completed.</summary>
    Running,

    /// <summary>The layer completed successfully.</summary>
    Success,

    /// <summary>The layer completed unsuccessfully.</summary>
    Failure,
}

/// <summary>Determines what an execution does when its root region reaches a terminal status.</summary>
public enum RootCompletion
{
    /// <summary>The execution stays active and the next tick evaluates the root again.</summary>
    Repeat,

    /// <summary>The execution ends its remaining activations and stops evaluating.</summary>
    Finish,
}

/// <summary>Why a task or FSM state activation ended.</summary>
public enum ExitCause
{
    /// <summary>The activation reported its own terminal status.</summary>
    Completed,

    /// <summary>The graph itself ended the activation through a transition, abort, or finish.</summary>
    Preempted,

    /// <summary>The execution was stopped explicitly.</summary>
    Cancelled,

    /// <summary>The execution was stopped because its owner was disabled.</summary>
    Disabled,

    /// <summary>The execution was restarted.</summary>
    Reset,

    /// <summary>The graph was replaced.</summary>
    Replaced,

    /// <summary>The owner was destroyed.</summary>
    OwnerLost,
}

/// <summary>Whether an execution can still advance.</summary>
public enum ExecutionPhase
{
    /// <summary>The execution is live and ticks evaluate it.</summary>
    Active,

    /// <summary>The execution was stopped; only a reset or graph replacement revives it.</summary>
    Stopped,

    /// <summary>The root completed under <see cref="RootCompletion.Finish"/>.</summary>
    Finished,
}

/// <summary>Who advances an execution. Only the owner of the clock can tick it.</summary>
public enum BehaviorClock
{
    /// <summary>A script advances the execution by ticking it.</summary>
    Manual,

    /// <summary>The frame update advances the execution.</summary>
    Frame,

    /// <summary>The fixed-timestep update advances the execution.</summary>
    Fixed,
}

/// <summary>What happens to the time that passes while an execution is paused.</summary>
public enum PausePolicy
{
    /// <summary>Paused time is discarded, so timers continue where they stopped.</summary>
    Freeze,

    /// <summary>The first evaluation after resuming covers the paused time, so timers keep wall time.</summary>
    CatchUp,
}

/// <summary>Whether an execution accepted a posted outcome.</summary>
public enum FeedbackResult
{
    /// <summary>The outcome will be delivered at the start of a later evaluation.</summary>
    Queued,

    /// <summary>The activation has ended or never belonged to this execution.</summary>
    StaleExecution,

    /// <summary>The bounded queue is full, so the outcome was not kept.</summary>
    QueueFull,
}

/// <summary>Determines when a <c>Parallel</c> behavior-tree node resolves.</summary>
public enum ParallelPolicy
{
    /// <summary>Succeeds when any child succeeds; fails only when every child fails.</summary>
    RequireOne,

    /// <summary>Succeeds when every child succeeds; fails as soon as any child fails.</summary>
    RequireAll,
}

/// <summary>Controls which running subtrees a reactive <c>Guard</c> aborts when its condition turns false.</summary>
public enum AbortPolicy
{
    /// <summary>The guard does not abort any running subtree; it simply reports failure.</summary>
    None,

    /// <summary>The guard aborts its own running child subtree.</summary>
    Self,

    /// <summary>The guard aborts lower-priority siblings that are still running.</summary>
    LowerPriority,

    /// <summary>The guard aborts both its own subtree and lower-priority siblings.</summary>
    Both,
}
