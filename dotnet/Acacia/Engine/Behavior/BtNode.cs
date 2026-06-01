
#nullable enable

using System;
using System.Collections.Generic;

namespace Acacia.Engine.Behavior;

/// <summary>Identifies the kind of a behavior-tree node in a descriptor.</summary>
public enum BtNodeKind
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

/// <summary>
/// An immutable, serializable-friendly behavior-tree node. Leaves reference logic by name only;
/// no delegates are stored here. Build trees via <see cref="GraphBuilder"/> rather than directly.
/// </summary>
public sealed class BtNode
{
    private static readonly IReadOnlyList<BtNode> EmptyChildren = Array.Empty<BtNode>();

    /// <summary>Initializes a new instance of the <see cref="BtNode"/> class.</summary>
    public BtNode(
        BtNodeKind kind,
        IReadOnlyList<BtNode>? children = null,
        string? leafName = null,
        ParallelPolicy parallelPolicy = ParallelPolicy.RequireOne,
        AbortPolicy abortPolicy = AbortPolicy.None,
        int repeatCount = -1,
        float seconds = 0f)
    {
        Kind = kind;
        Children = children ?? EmptyChildren;
        LeafName = leafName;
        ParallelPolicy = parallelPolicy;
        AbortPolicy = abortPolicy;
        RepeatCount = repeatCount;
        Seconds = seconds;
    }

    /// <summary>Gets the node kind.</summary>
    public BtNodeKind Kind { get; }

    /// <summary>Gets the child nodes (empty for leaves).</summary>
    public IReadOnlyList<BtNode> Children { get; }

    /// <summary>Gets the referenced leaf/region/condition name, or <see langword="null"/> for composites and decorators without a name.</summary>
    public string? LeafName { get; }

    /// <summary>Gets the parallel resolution policy (only meaningful for <see cref="BtNodeKind.Parallel"/>).</summary>
    public ParallelPolicy ParallelPolicy { get; }

    /// <summary>Gets the abort policy (only meaningful for <see cref="BtNodeKind.Guard"/>).</summary>
    public AbortPolicy AbortPolicy { get; }

    /// <summary>Gets the repeat count for <see cref="BtNodeKind.Repeat"/> (-1 means forever).</summary>
    public int RepeatCount { get; }

    /// <summary>Gets the duration in seconds for <see cref="BtNodeKind.Wait"/>, <see cref="BtNodeKind.Cooldown"/>, and <see cref="BtNodeKind.Timeout"/>.</summary>
    public float Seconds { get; }
}
