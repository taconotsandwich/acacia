
#nullable enable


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
        float seconds = 0f,
        BehaviorTaskConfig? taskConfig = null)
    {
        BehaviorGuards.RequireBtNodeKind(kind, nameof(kind));
        BehaviorGuards.RequireParallelPolicy(parallelPolicy, nameof(parallelPolicy));
        BehaviorGuards.RequireAbortPolicy(abortPolicy, nameof(abortPolicy));
        Kind = kind;
        Children = BehaviorGuards.CopyList(children, nameof(children));
        LeafName = leafName;
        TaskConfig = taskConfig;
        ParallelPolicy = parallelPolicy;
        AbortPolicy = abortPolicy;
        RepeatCount = repeatCount;
        Seconds = BehaviorGuards.RequireDuration(seconds, nameof(seconds));
        RequireConfigOnTask();
        ValidateShape();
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

    /// <summary>
    /// Gets the typed configuration of a <see cref="BtNodeKind.Task"/> node. A node that carries one
    /// runs the registered task type <see cref="LeafName"/> identifies; a node without one calls the
    /// owner's method of that name.
    /// </summary>
    public BehaviorTaskConfig? TaskConfig { get; }

    private void ValidateShape()
    {
        switch (Kind)
        {
            case BtNodeKind.Sequence:
            case BtNodeKind.Selector:
            case BtNodeKind.Parallel:
                RequireChildCountAtLeast(1);
                RequireNoLeafName();
                break;
            case BtNodeKind.Invert:
            case BtNodeKind.Cooldown:
            case BtNodeKind.Timeout:
                RequireChildCount(1);
                RequireNoLeafName();
                break;
            case BtNodeKind.Repeat:
                RequireChildCount(1);
                RequireNoLeafName();
                if (RepeatCount < -1 || RepeatCount == 0)
                    throw new ArgumentOutOfRangeException(nameof(RepeatCount), RepeatCount, "Repeat count must be -1 or greater than zero.");
                break;
            case BtNodeKind.Guard:
                RequireChildCount(1);
                BehaviorGuards.RequireName(LeafName, nameof(LeafName));
                break;
            case BtNodeKind.Wait:
                RequireChildCount(0);
                RequireNoLeafName();
                break;
            case BtNodeKind.Task:
            case BtNodeKind.Condition:
            case BtNodeKind.Run:
                RequireChildCount(0);
                BehaviorGuards.RequireName(LeafName, nameof(LeafName));
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(Kind), Kind, "Unknown BT node kind.");
        }
    }

    private void RequireConfigOnTask()
    {
        if (TaskConfig is not null && Kind != BtNodeKind.Task)
            throw new ArgumentException($"{Kind} must not carry task configuration.", nameof(TaskConfig));
    }

    private void RequireChildCount(int expected)
    {
        if (Children.Count != expected)
            throw new ArgumentException($"{Kind} requires {expected} child node(s).", nameof(Children));
    }

    private void RequireChildCountAtLeast(int minimum)
    {
        if (Children.Count < minimum)
            throw new ArgumentException($"{Kind} requires at least {minimum} child node(s).", nameof(Children));
    }

    private void RequireNoLeafName()
    {
        if (LeafName is not null)
            throw new ArgumentException($"{Kind} must not carry a leaf name.", nameof(LeafName));
    }
}
