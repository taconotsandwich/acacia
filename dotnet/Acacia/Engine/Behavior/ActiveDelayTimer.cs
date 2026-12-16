#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>An active FSM transition delay timer, captured for debugging.</summary>
internal readonly struct ActiveDelayTimer
{
    /// <summary>Initializes a new instance of the <see cref="ActiveDelayTimer"/> struct.</summary>
    public ActiveDelayTimer(string region, string fromState, string toState, float elapsed, float delay)
    {
        BehaviorGuards.RequireName(region, nameof(region));
        BehaviorGuards.RequireName(fromState, nameof(fromState));
        BehaviorGuards.RequireName(toState, nameof(toState));
        BehaviorGuards.RequireDuration(elapsed, nameof(elapsed));
        BehaviorGuards.RequireDuration(delay, nameof(delay));
        Region = region;
        FromState = fromState;
        ToState = toState;
        Elapsed = elapsed;
        Delay = delay;
    }

    /// <summary>Gets the region containing the transition.</summary>
    public string Region { get; }

    /// <summary>Gets the source state of the transition.</summary>
    public string FromState { get; }

    /// <summary>Gets the destination state of the transition.</summary>
    public string ToState { get; }

    /// <summary>Gets the elapsed time accumulated toward the delay.</summary>
    public float Elapsed { get; }

    /// <summary>Gets the delay threshold.</summary>
    public float Delay { get; }
}
