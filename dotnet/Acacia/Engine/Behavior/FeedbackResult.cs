
#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Whether an execution accepted a posted outcome.</summary>
public enum FeedbackResult
{
    /// <summary>The outcome will be delivered at the start of a later evaluation.</summary>
    Queued,

    /// <summary>The activation has ended or never belonged to this execution.</summary>
    StaleExecution,

    /// <summary>The bounded queue is full, so the outcome was not kept.</summary>
    QueueFull,
}
