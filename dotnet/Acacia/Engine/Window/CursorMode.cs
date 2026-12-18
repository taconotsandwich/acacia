namespace Acacia.Engine.Window;

/// <summary>Controls how the cursor image is rendered.</summary>
public enum CursorMode : byte
{
    /// <summary>Use hardware cursor when supported (OS composites at monitor refresh rate).</summary>
    Auto = 0,

    /// <summary>
    /// Render the cursor as a screen-space sprite. Unsupported: the engine draws no cursor of its own.
    /// </summary>
    ForceSoftware = 1,
}
