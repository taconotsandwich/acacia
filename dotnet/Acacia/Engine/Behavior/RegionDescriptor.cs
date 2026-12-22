#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// An immutable region descriptor: either an FSM (states + transitions) or a behavior tree (root node).
/// </summary>
internal sealed class RegionDescriptor
{
    private static readonly IReadOnlyList<StateDescriptor> EmptyStates = Array.Empty<StateDescriptor>();
    private static readonly IReadOnlyList<TransitionDescriptor> EmptyTransitions = Array.Empty<TransitionDescriptor>();

    /// <summary>Initializes a new instance of the <see cref="RegionDescriptor"/> class.</summary>
    public RegionDescriptor(
        string name,
        RegionKind kind,
        string? initialState = null,
        IReadOnlyList<StateDescriptor>? states = null,
        IReadOnlyList<TransitionDescriptor>? transitions = null,
        BtNode? root = null
    )
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireRegionKind(kind, nameof(kind));
        BehaviorGuards.RequireOptionalName(initialState, nameof(initialState));
        Kind = kind;
        if (kind == RegionKind.Fsm && root is not null)
            throw new ArgumentException("FSM regions must not carry a behavior-tree root.", nameof(root));
        if (
            kind == RegionKind.BehaviorTree
            && (initialState is not null || states is not null || transitions is not null)
        )
            throw new ArgumentException(
                "Behavior-tree regions must not carry FSM state or transition descriptors.",
                nameof(kind)
            );

        Name = name;
        InitialState = initialState;
        States = BehaviorGuards.CopyList(states, nameof(states));
        Transitions = BehaviorGuards.CopyList(transitions, nameof(transitions));
        Root = root;
    }

    /// <summary>Gets the unique region name.</summary>
    public string Name { get; }

    /// <summary>Gets the region kind.</summary>
    public RegionKind Kind { get; }

    /// <summary>Gets the initial state name for an FSM region, or <see langword="null"/> for a BT region.</summary>
    public string? InitialState { get; }

    /// <summary>Gets the FSM state descriptors (empty for a BT region).</summary>
    public IReadOnlyList<StateDescriptor> States { get; }

    /// <summary>Gets the FSM transition descriptors (empty for a BT region).</summary>
    public IReadOnlyList<TransitionDescriptor> Transitions { get; }

    /// <summary>Gets the BT root node for a BT region, or <see langword="null"/> for an FSM region.</summary>
    public BtNode? Root { get; }
}
