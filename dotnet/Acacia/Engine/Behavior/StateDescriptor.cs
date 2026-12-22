#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// An immutable FSM state descriptor. Enter/update/exit hooks reference action names; an optional
/// <see cref="Body"/> names a sub-region ticked while the state is active, and <see cref="Terminal"/>
/// marks the status this region reports upward while the state is active.
/// </summary>
internal sealed class StateDescriptor
{
    private static readonly IReadOnlyList<string> EmptyNames = Array.Empty<string>();

    /// <summary>Initializes a new instance of the <see cref="StateDescriptor"/> class.</summary>
    public StateDescriptor(
        string name,
        IReadOnlyList<string>? onEnter = null,
        IReadOnlyList<string>? onUpdate = null,
        IReadOnlyList<string>? onExit = null,
        string? body = null,
        LayerStatus? terminal = null
    )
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

    /// <summary>
    /// Gets the status this region reports upward while this state is active, or <see langword="null"/> (Running).
    /// </summary>
    public LayerStatus? Terminal { get; }
}
