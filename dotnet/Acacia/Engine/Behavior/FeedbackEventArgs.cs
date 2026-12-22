#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Provides data for the <see cref="BehaviorRunner.OnFeedback"/> event.</summary>
/// <remarks>
/// Outcomes are delivered at the start of an evaluation, in the order they were posted, while the
/// activation they name is still alive. The runtime gives <see cref="Kind"/> and <see cref="Value"/>
/// no meaning: the sender and the handler agree on them.
/// </remarks>
public sealed class FeedbackEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="FeedbackEventArgs"/> class.</summary>
    /// <param name="execution">The identity of the activation the outcome was posted for.</param>
    /// <param name="kind">What the outcome reports, as the sender and the handler agree.</param>
    /// <param name="value">The sender's outcome value.</param>
    public FeedbackEventArgs(ExecutionId execution, FeedbackKind kind, ulong value)
    {
        Execution = execution;
        Kind = kind;
        Value = value;
    }

    /// <summary>Gets the identity of the activation the outcome was posted for.</summary>
    public ExecutionId Execution { get; }

    /// <summary>Gets what the outcome reports, as the sender and the handler agree.</summary>
    public FeedbackKind Kind { get; }

    /// <summary>Gets the sender's outcome value.</summary>
    public ulong Value { get; }
}
