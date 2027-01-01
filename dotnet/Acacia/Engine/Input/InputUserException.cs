namespace Acacia.Engine.Input;

/// <summary>A call on an input user was refused.</summary>
public sealed class InputUserException : InvalidOperationException
{
    internal InputUserException(InputUserError error, string message)
        : base(message) => Error = error;

    /// <summary>What was wrong.</summary>
    public InputUserError Error { get; }
}
