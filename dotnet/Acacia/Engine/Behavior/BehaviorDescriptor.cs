
#nullable enable


namespace Acacia.Engine.Behavior;

/// <summary>The kind of a region within a behavior graph.</summary>
public enum RegionKind
{
    /// <summary>A finite state machine region.</summary>
    Fsm,

    /// <summary>A behavior-tree region.</summary>
    BehaviorTree,
}

/// <summary>The wildcard source-state key that matches any state in an FSM region.</summary>
public static class FsmWildcard
{
    /// <summary>The wildcard key (<c>"*"</c>) matching any source state.</summary>
    public const string AnyState = "*";
}

/// <summary>
/// An immutable, serializable-friendly FSM transition descriptor. Logic (conditions/guards) is
/// referenced by name; the <see cref="OnStatus"/> variant fires when a state's body region finishes
/// with the given status instead of evaluating a condition.
/// </summary>
public sealed class TransitionDescriptor
{
    /// <summary>Initializes a new instance of the <see cref="TransitionDescriptor"/> class.</summary>
    public TransitionDescriptor(
        string from,
        string to,
        int priority = 0,
        float delay = 0f,
        string? condition = null,
        string? guard = null,
        LayerStatus? onStatus = null)
    {
        BehaviorGuards.RequireName(from, nameof(from));
        BehaviorGuards.RequireName(to, nameof(to));
        BehaviorGuards.RequireDuration(delay, nameof(delay));
        BehaviorGuards.RequireOptionalName(condition, nameof(condition));
        BehaviorGuards.RequireOptionalName(guard, nameof(guard));
        BehaviorGuards.RequireLayerStatus(onStatus, nameof(onStatus));
        if (onStatus is not null && (condition is not null || guard is not null || delay != 0f))
        {
            throw new ArgumentException(
                "Body-status transitions must not also declare condition, guard, or delay fields.",
                nameof(onStatus));
        }

        From = from;
        To = to;
        Priority = priority;
        Delay = delay;
        Condition = condition;
        Guard = guard;
        OnStatus = onStatus;
    }

    /// <summary>Gets the source state key, or <see cref="FsmWildcard.AnyState"/>.</summary>
    public string From { get; }

    /// <summary>Gets the destination state key.</summary>
    public string To { get; }

    /// <summary>Gets the transition priority; lower values are evaluated first.</summary>
    public int Priority { get; }

    /// <summary>Gets the minimum time, in seconds, that must elapse before the transition can fire.</summary>
    public float Delay { get; }

    /// <summary>Gets the primary condition name evaluated as the transition guard, or <see langword="null"/>.</summary>
    public string? Condition { get; }

    /// <summary>Gets an additional guard condition name that must also pass, or <see langword="null"/>.</summary>
    public string? Guard { get; }

    /// <summary>Gets the body-completion status that fires this transition, or <see langword="null"/> for a condition-driven transition.</summary>
    public LayerStatus? OnStatus { get; }

    /// <summary>Gets a value indicating whether this transition matches any source state.</summary>
    public bool IsAnyState => string.Equals(From, FsmWildcard.AnyState, StringComparison.Ordinal);
}

/// <summary>
/// An immutable FSM state descriptor. Enter/update/exit hooks reference action names; an optional
/// <see cref="Body"/> names a sub-region ticked while the state is active, and <see cref="Terminal"/>
/// marks the status this region reports upward while the state is active.
/// </summary>
public sealed class StateDescriptor
{
    private static readonly IReadOnlyList<string> EmptyNames = Array.Empty<string>();

    /// <summary>Initializes a new instance of the <see cref="StateDescriptor"/> class.</summary>
    public StateDescriptor(
        string name,
        IReadOnlyList<string>? onEnter = null,
        IReadOnlyList<string>? onUpdate = null,
        IReadOnlyList<string>? onExit = null,
        string? body = null,
        LayerStatus? terminal = null)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireOptionalName(body, nameof(body));
        BehaviorGuards.RequireLayerStatus(terminal, nameof(terminal));
        Name = name;
        OnEnter = BehaviorGuards.CopyNameList(onEnter, nameof(onEnter));
        OnUpdate = BehaviorGuards.CopyNameList(onUpdate, nameof(onUpdate));
        OnExit = BehaviorGuards.CopyNameList(onExit, nameof(onExit));
        Body = body;
        Terminal = terminal;
    }

    /// <summary>Gets the unique state name.</summary>
    public string Name { get; }

    /// <summary>Gets the action names invoked when the state is entered.</summary>
    public IReadOnlyList<string> OnEnter { get; }

    /// <summary>Gets the action names invoked each tick while the state is active and no transition fires.</summary>
    public IReadOnlyList<string> OnUpdate { get; }

    /// <summary>Gets the action names invoked when the state is exited.</summary>
    public IReadOnlyList<string> OnExit { get; }

    /// <summary>Gets the name of a sub-region ticked while this state is active, or <see langword="null"/>.</summary>
    public string? Body { get; }

    /// <summary>Gets the status this region reports upward while this state is active, or <see langword="null"/> (Running).</summary>
    public LayerStatus? Terminal { get; }
}

/// <summary>An immutable region descriptor: either an FSM (states + transitions) or a behavior tree (root node).</summary>
public sealed class RegionDescriptor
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
        BtNode? root = null)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireRegionKind(kind, nameof(kind));
        BehaviorGuards.RequireOptionalName(initialState, nameof(initialState));
        Kind = kind;
        if (kind == RegionKind.Fsm && root is not null)
            throw new ArgumentException("FSM regions must not carry a behavior-tree root.", nameof(root));
        if (kind == RegionKind.BehaviorTree && (initialState is not null || states is not null || transitions is not null))
            throw new ArgumentException("Behavior-tree regions must not carry FSM state or transition descriptors.", nameof(kind));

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

/// <summary>
/// An immutable behavior-graph descriptor: a set of named regions, one marked root. This is pure
/// data; bind logic via a <see cref="LeafTable"/> and execute with a <see cref="BehaviorRunner"/>.
/// </summary>
public sealed class BehaviorGraphDescriptor
{
    private readonly Dictionary<string, RegionDescriptor> _regionsByName;

    /// <summary>Initializes a new instance of the <see cref="BehaviorGraphDescriptor"/> class.</summary>
    /// <param name="rootRegion">The name of the root region.</param>
    /// <param name="regions">The regions comprising the graph.</param>
    /// <param name="rootCompletion">What an execution does when the root reaches a terminal status.</param>
    /// <exception cref="ArgumentException">No region matches <paramref name="rootRegion"/>, or region names collide.</exception>
    public BehaviorGraphDescriptor(
        string rootRegion,
        IReadOnlyList<RegionDescriptor> regions,
        RootCompletion rootCompletion = RootCompletion.Repeat)
    {
        BehaviorGuards.RequireName(rootRegion, nameof(rootRegion));
        ArgumentNullException.ThrowIfNull(regions);
        BehaviorGuards.RequireRootCompletion(rootCompletion, nameof(rootCompletion));
        RootRegion = rootRegion;
        RootCompletion = rootCompletion;
        Regions = BehaviorGuards.CopyList(regions, nameof(regions));

        _regionsByName = new Dictionary<string, RegionDescriptor>(StringComparer.Ordinal);
        foreach (var region in Regions)
        {
            if (_regionsByName.ContainsKey(region.Name))
            {
                throw new ArgumentException($"Region '{region.Name}' is declared more than once.", nameof(regions));
            }

            _regionsByName[region.Name] = region;
        }

        if (!_regionsByName.ContainsKey(rootRegion))
        {
            throw new ArgumentException($"Root region '{rootRegion}' is not declared.", nameof(rootRegion));
        }

        BehaviorGraphShapeValidator.Validate(this);
    }

    /// <summary>Gets the name of the root region.</summary>
    public string RootRegion { get; }

    /// <summary>Gets what an execution does when the root reaches a terminal status.</summary>
    public RootCompletion RootCompletion { get; }

    /// <summary>Gets the regions comprising the graph.</summary>
    public IReadOnlyList<RegionDescriptor> Regions { get; }

    /// <summary>Attempts to resolve a region by name.</summary>
    internal bool TryGetRegion(string name, out RegionDescriptor region) =>
        _regionsByName.TryGetValue(name, out region!);
}
