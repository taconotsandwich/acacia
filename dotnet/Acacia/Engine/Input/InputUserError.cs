namespace Acacia.Engine.Input;

/// <summary>Why a call on an input user was refused.</summary>
public enum InputUserError : byte
{
    /// <summary>The user does not exist, or was removed.</summary>
    InvalidUser = 0,

    /// <summary>The primary user cannot be removed.</summary>
    PrimaryRemoval = 1,

    /// <summary>No user index is left.</summary>
    IndicesExhausted = 2,

    /// <summary>The device is not connected.</summary>
    DisconnectedDevice = 3,

    /// <summary>The project declares no such control scheme.</summary>
    UndeclaredScheme = 4,
}
