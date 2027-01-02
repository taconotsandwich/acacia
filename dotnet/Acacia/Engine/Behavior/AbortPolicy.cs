#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Controls which running subtrees a reactive <c>Guard</c> aborts when its condition turns false.</summary>
public enum AbortPolicy : byte
{
    /// <summary>The guard does not abort any running subtree; it simply reports failure.</summary>
    None,

    /// <summary>The guard aborts its own running child subtree.</summary>
    SelfOnly,

    /// <summary>The guard aborts lower-priority siblings that are still running.</summary>
    LowerPriority,

    /// <summary>The guard aborts both its own subtree and lower-priority siblings.</summary>
    Both,
}
