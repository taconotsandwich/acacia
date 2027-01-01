namespace Acacia.Engine.Input;

/// <summary>Why a binding, rebind or processor override was refused.</summary>
public enum BindingError : byte
{
    /// <summary>The user does not exist, or was removed.</summary>
    InvalidUser = 0,

    /// <summary>The slot names no authored binding.</summary>
    InvalidSlot = 1,

    /// <summary>The binding has no such composite part.</summary>
    InvalidPart = 2,

    /// <summary>No control was given.</summary>
    EmptyPath = 3,

    /// <summary>Another binding slot already uses the control.</summary>
    Conflict = 4,

    /// <summary>The control stays as it is while text input is active.</summary>
    ReservedForTextEditing = 5,

    /// <summary>The action is not in the loaded action maps.</summary>
    UnknownAction = 6,

    /// <summary>A scale is not finite and above zero, or a deadzone is not from zero up to one.</summary>
    InvalidProcessorOverrides = 7,

    /// <summary>The timeout is not finite and zero or more seconds.</summary>
    InvalidTimeout = 8,
}
