namespace Acacia.Engine;

/// <summary>Why a clock of <see cref="Time"/> could not be changed.</summary>
public enum ClockError : byte
{
    /// <summary>The clock exists already.</summary>
    AlreadyExists = 0,

    /// <summary>The clock does not exist.</summary>
    NotFound = 1,

    /// <summary>The built-in clock cannot be scaled or paused.</summary>
    ImmutableClock = 2,

    /// <summary>The built-in clock cannot be removed.</summary>
    CannotRemoveBuiltin = 3,
}
