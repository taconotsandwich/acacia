#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Represents a single recorded behavior-graph state change.</summary>
/// <remarks>Mirrors the v1 <c>StateChangeRecord</c> with an added <see cref="Region"/>.</remarks>
internal readonly struct BehaviorStateChangeRecord
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorStateChangeRecord"/> struct.</summary>
    public BehaviorStateChangeRecord(string region, string? fromState, string toState, int priority, bool wasForced)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireOptionalName(fromState, nameof(fromState));
        BehaviorGuards.RequireName(toState, nameof(toState));
        Region = region;
        FromState = fromState;
        ToState = toState;
        Priority = priority;
        WasForced = wasForced;
    }

    /// <summary>Gets the region that changed state.</summary>
    public string Region { get; }

    /// <summary>Gets the previous state key.</summary>
    public string? FromState { get; }

    /// <summary>Gets the new state key.</summary>
    public string ToState { get; }

    /// <summary>Gets the transition priority.</summary>
    public int Priority { get; }

    /// <summary>Gets a value indicating whether the transition was forced.</summary>
    public bool WasForced { get; }
}
