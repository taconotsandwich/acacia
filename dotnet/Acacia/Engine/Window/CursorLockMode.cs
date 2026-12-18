namespace Acacia.Engine.Window;

/// <summary>Controls how the cursor behaves relative to the window.</summary>
public enum CursorLockMode : byte
{
    /// <summary>The cursor moves freely.</summary>
    None = 0,

    /// <summary>The cursor is locked to the center of the window.</summary>
    Locked = 1,

    /// <summary>The cursor is confined within the window bounds.</summary>
    Confined = 2,
}
