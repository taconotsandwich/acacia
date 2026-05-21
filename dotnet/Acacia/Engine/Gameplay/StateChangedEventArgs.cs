namespace Acacia.Engine.Gameplay;

/// <summary>Payload for <see cref="StateMachineBase.OnStateChanged"/>.</summary>
public sealed class StateChangedEventArgs : EventArgs
{
    /// <summary>State the machine transitioned from.</summary>
    public string FromState { get; }

    /// <summary>State the machine transitioned to.</summary>
    public string ToState { get; }

    /// <summary>Priority of the transition that fired.</summary>
    public int TransitionPriority { get; }

    /// <summary>Whether <see cref="StateMachineBase.ForceTransition"/> was used.</summary>
    public bool WasForced { get; }

    public StateChangedEventArgs(
        string fromState,
        string toState,
        int transitionPriority,
        bool wasForced)
    {
        FromState = fromState;
        ToState = toState;
        TransitionPriority = transitionPriority;
        WasForced = wasForced;
    }
}
