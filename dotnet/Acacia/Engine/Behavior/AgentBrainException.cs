namespace Acacia.Engine.Behavior;

/// <summary>An <see cref="AgentBrain"/> could not carry out an operation.</summary>
public sealed class AgentBrainException : InvalidOperationException
{
    /// <summary>Why the operation was refused.</summary>
    public AgentBrainError Error { get; }

    internal AgentBrainException(AgentBrainError error, string message)
        : base(message) => Error = error;
}
