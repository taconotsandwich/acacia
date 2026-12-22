#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// An immutable, serializable-friendly FSM transition descriptor. Logic (conditions/guards) is
/// referenced by name; the <see cref="OnStatus"/> variant fires when a state's body region finishes
/// with the given status instead of evaluating a condition.
/// </summary>
internal sealed class TransitionDescriptor
{
    /// <summary>Initializes a new instance of the <see cref="TransitionDescriptor"/> class.</summary>
    public TransitionDescriptor(
        string from,
        string to,
        int priority = 0,
        float delay = 0f,
        string? condition = null,
        string? guard = null,
        LayerStatus? onStatus = null
    )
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
                nameof(onStatus)
            );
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

    /// <summary>
    /// Gets the body-completion status that fires this transition, or <see langword="null"/> for a condition-driven
    /// transition.
    /// </summary>
    public LayerStatus? OnStatus { get; }

    /// <summary>Gets a value indicating whether this transition matches any source state.</summary>
    public bool IsAnyState => string.Equals(From, FsmWildcard.AnyState, StringComparison.Ordinal);
}
