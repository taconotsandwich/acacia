#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>What a task observing a signal does when the signal is absent.</summary>
public enum AnimationObservation
{
    /// <summary>Fail, so the check reads as a condition.</summary>
    Check,

    /// <summary>Keep running until the signal appears.</summary>
    Wait,
}
