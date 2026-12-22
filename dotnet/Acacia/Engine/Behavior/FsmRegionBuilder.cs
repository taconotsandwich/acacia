#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Builds an FSM region: states and transitions.</summary>
internal sealed class FsmRegionBuilder : RegionBuilder
{
    private readonly string _name;
    private readonly string _initial;
    private readonly List<StateDescriptor> _states = new();
    private readonly List<TransitionDescriptor> _transitions = new();

    internal FsmRegionBuilder(string name, string initial)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireName(initial, nameof(initial));
        _name = name;
        _initial = initial;
    }

    /// <summary>Adds a state.</summary>
    /// <param name="name">The unique state name.</param>
    /// <param name="onEnter">Action names invoked on enter.</param>
    /// <param name="onUpdate">Action names invoked on update.</param>
    /// <param name="onExit">Action names invoked on exit.</param>
    /// <param name="body">Optional nested region name ticked while active.</param>
    /// <param name="terminal">Optional status reported upward while in this state.</param>
    public FsmRegionBuilder State(
        string name,
        string[]? onEnter = null,
        string[]? onUpdate = null,
        string[]? onExit = null,
        string? body = null,
        LayerStatus? terminal = null
    )
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireOptionalName(body, nameof(body));
        BehaviorGuards.RequireLayerStatus(terminal, nameof(terminal));
        _states.Add(new StateDescriptor(name, onEnter, onUpdate, onExit, body, terminal));
        return this;
    }

    /// <summary>Adds a condition-driven transition.</summary>
    /// <param name="from">Source state, or <see cref="FsmWildcard.AnyState"/>.</param>
    /// <param name="to">Destination state.</param>
    /// <param name="priority">Transition priority (lower fires first).</param>
    /// <param name="delay">Minimum seconds in the source state before firing.</param>
    /// <param name="condition">Optional condition name evaluated as the guard.</param>
    /// <param name="guard">Optional second condition name that must also pass.</param>
    public FsmRegionBuilder Transition(
        string from,
        string to,
        int priority = 0,
        float delay = 0f,
        string? condition = null,
        string? guard = null
    )
    {
        BehaviorGuards.RequireName(from, nameof(from));
        BehaviorGuards.RequireName(to, nameof(to));
        BehaviorGuards.RequireDuration(delay, nameof(delay));
        BehaviorGuards.RequireOptionalName(condition, nameof(condition));
        BehaviorGuards.RequireOptionalName(guard, nameof(guard));
        _transitions.Add(new TransitionDescriptor(from, to, priority, delay, condition, guard));
        return this;
    }

    /// <summary>
    /// Adds a transition that fires when the source state's body region finishes with the given status.
    /// </summary>
    /// <param name="from">Source state (must have a body region).</param>
    /// <param name="to">Destination state.</param>
    /// <param name="on">The body-completion status that fires the transition.</param>
    /// <param name="priority">Transition priority (lower fires first).</param>
    public FsmRegionBuilder Transition(string from, string to, LayerStatus on, int priority = 0)
    {
        BehaviorGuards.RequireName(from, nameof(from));
        BehaviorGuards.RequireName(to, nameof(to));
        BehaviorGuards.RequireLayerStatus(on, nameof(on));
        _transitions.Add(new TransitionDescriptor(from, to, priority, onStatus: on));
        return this;
    }

    internal override RegionDescriptor BuildRegion() => new(_name, RegionKind.Fsm, _initial, _states, _transitions);
}
