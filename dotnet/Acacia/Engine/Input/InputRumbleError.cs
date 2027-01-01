namespace Acacia.Engine.Input;

/// <summary>Why driving the motors, triggers or light bar of a user's devices was refused.</summary>
public enum InputRumbleError : byte
{
    /// <summary>The user does not exist, or was removed.</summary>
    InvalidUser = 0,

    /// <summary>A strength is not between zero and one.</summary>
    InvalidIntensity = 1,

    /// <summary>The duration is not finite and zero or more seconds.</summary>
    InvalidDuration = 2,

    /// <summary>A curve has no key, or a key at a time that is not finite.</summary>
    InvalidCurve = 3,

    /// <summary>A position, strength or amplitude of the trigger effect is not between zero and one.</summary>
    InvalidTriggerEffect = 4,

    /// <summary>Red, green or blue is not between zero and one.</summary>
    InvalidColor = 5,
}
