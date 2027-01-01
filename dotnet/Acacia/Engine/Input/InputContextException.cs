namespace Acacia.Engine.Input;

/// <summary>Pushing an input context was refused.</summary>
public sealed class InputContextException : InvalidOperationException
{
    internal InputContextException(InputContextError error, string message)
        : base(message) => Error = error;

    /// <summary>What was wrong.</summary>
    public InputContextError Error { get; }
}
