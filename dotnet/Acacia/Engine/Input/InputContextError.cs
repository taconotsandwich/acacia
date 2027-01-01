namespace Acacia.Engine.Input;

/// <summary>Why pushing an input context was refused.</summary>
public enum InputContextError : byte
{
    /// <summary>The context names no map.</summary>
    InvalidMap = 0,

    /// <summary>The user already has 64 active contexts.</summary>
    Capacity = 1,

    /// <summary>No context id is left.</summary>
    IdExhausted = 2,

    /// <summary>The user does not exist, or was removed.</summary>
    UnknownUser = 3,
}
