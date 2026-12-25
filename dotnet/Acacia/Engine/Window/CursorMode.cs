namespace Acacia.Engine.Window;

/// <summary>Controls how the cursor image is rendered.</summary>
[NoRustTwin("Only Cursor.SetCursor takes it, and a Rust script sets no cursor picture.")]
public enum CursorMode : byte
{
    /// <summary>Use hardware cursor when supported (OS composites at monitor refresh rate).</summary>
    Auto = 0,

    /// <summary>
    /// Render the cursor as a screen-space sprite. Unsupported: the engine draws no cursor of its own.
    /// </summary>
    ForceSoftware = 1,
}
