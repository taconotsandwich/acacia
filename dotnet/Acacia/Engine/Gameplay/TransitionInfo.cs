namespace Acacia.Engine.Gameplay;

/// <summary>Read-only descriptor of a transition, used for debug inspection.</summary>
public readonly struct TransitionInfo
{
    /// <summary>Source state name, or <c>"*"</c> for any-state.</summary>
    public string From { get; init; }

    /// <summary>Target state name.</summary>
    public string To { get; init; }

    /// <summary>Lower value = higher priority.</summary>
    public int Priority { get; init; }

    /// <summary>Seconds the condition must stay true before firing. Zero = immediate.</summary>
    public float Delay { get; init; }

    /// <summary>True if a guard condition is attached and will be re-checked after the delay.</summary>
    public bool HasGuardCondition { get; init; }
}
