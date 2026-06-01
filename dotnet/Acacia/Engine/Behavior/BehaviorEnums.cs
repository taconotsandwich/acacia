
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
