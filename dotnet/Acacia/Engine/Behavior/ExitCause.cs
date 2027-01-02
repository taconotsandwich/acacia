#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Why a task or FSM state activation ended.</summary>
public enum ExitCause : byte
{
    /// <summary>The activation reported its own terminal status.</summary>
    Completed,

    /// <summary>The graph itself ended the activation through a transition, abort, or finish.</summary>
    Preempted,

    /// <summary>The execution was stopped explicitly.</summary>
    Cancelled,

    /// <summary>The execution was stopped because its owner was disabled.</summary>
    Disabled,

    /// <summary>The execution was restarted.</summary>
    Reset,

    /// <summary>The graph was replaced.</summary>
    Replaced,

    /// <summary>The owner was destroyed.</summary>
    OwnerLost,
}
