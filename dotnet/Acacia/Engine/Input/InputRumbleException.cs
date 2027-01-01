namespace Acacia.Engine.Input;

/// <summary>Driving the motors, triggers or light bar of a user's devices was refused.</summary>
public sealed class InputRumbleException : InvalidOperationException
{
    internal InputRumbleException(InputRumbleError error, string message)
        : base(message) => Error = error;

    /// <summary>What was wrong.</summary>
    public InputRumbleError Error { get; }
}
