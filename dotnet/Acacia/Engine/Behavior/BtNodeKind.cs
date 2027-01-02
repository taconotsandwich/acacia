#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Identifies the kind of a behavior-tree node in a descriptor.</summary>
public enum BtNodeKind : byte
{
    /// <summary>Runs children left-to-right, failing fast (composite).</summary>
    Sequence,

    /// <summary>Runs children left-to-right, succeeding fast (composite).</summary>
    Selector,

    /// <summary>Ticks all children every tick (composite).</summary>
    Parallel,

    /// <summary>Inverts a single child's Success/Failure (decorator).</summary>
    Invert,

    /// <summary>Re-runs a single child on completion up to a count (decorator).</summary>
    Repeat,

    /// <summary>Blocks re-entry of a single child for a cooldown window (decorator).</summary>
    Cooldown,

    /// <summary>Fails a single child if it exceeds a time budget (decorator).</summary>
    Timeout,

    /// <summary>Re-checks a condition each tick, guarding a single child (decorator).</summary>
    Guard,

    /// <summary>Succeeds after a fixed number of seconds elapse (leaf).</summary>
    Wait,

    /// <summary>Ticks a named task delegate (leaf).</summary>
    Task,

    /// <summary>Evaluates a named condition, mapping true/false to Success/Failure (leaf).</summary>
    Condition,

    /// <summary>Ticks a named sub-region and maps its outcome to a status (leaf).</summary>
    Run,
}
