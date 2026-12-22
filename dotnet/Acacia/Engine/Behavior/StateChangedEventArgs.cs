#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Provides data for the <see cref="BehaviorRunner.OnStateChanged"/> event.</summary>
/// <remarks>
/// This mirrors the v1 <c>Acacia.Engine.Gameplay.StateChangedEventArgs</c> shape and adds the
/// originating <see cref="Region"/> so that nested FSM regions can be disambiguated.
/// </remarks>
public sealed class StateChangedEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="StateChangedEventArgs"/> class.</summary>
    /// <param name="region">The name of the FSM region that changed state.</param>
    /// <param name="fromState">The previous state key, or <see langword="null"/> for the initial state.</param>
    /// <param name="toState">The new state key.</param>
    /// <param name="transitionPriority">The priority of the transition that fired.</param>
    /// <param name="wasForced">
    /// Whether the transition was forced via <see cref="BehaviorRunner.ForceState(string)"/>.
    /// </param>
    /// <param name="execution">The identity of the state activation that began.</param>
    public StateChangedEventArgs(
        string region,
        string? fromState,
        string toState,
        int transitionPriority,
        bool wasForced,
        ExecutionId execution
    )
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireOptionalName(fromState, nameof(fromState));
        BehaviorGuards.RequireName(toState, nameof(toState));
        Region = region;
        FromState = fromState;
        ToState = toState;
        TransitionPriority = transitionPriority;
        WasForced = wasForced;
        Execution = execution;
    }

    /// <summary>Gets the name of the FSM region that changed state.</summary>
    public string Region { get; }

    /// <summary>Gets the previous state key, or <see langword="null"/> for the initial state.</summary>
    public string? FromState { get; }

    /// <summary>Gets the new state key.</summary>
    public string ToState { get; }

    /// <summary>Gets the priority of the transition that fired.</summary>
    public int TransitionPriority { get; }

    /// <summary>Gets a value indicating whether the transition was forced.</summary>
    public bool WasForced { get; }

    /// <summary>Gets the identity of the state activation that began; re-entering a state yields a new one.</summary>
    public ExecutionId Execution { get; }
}
