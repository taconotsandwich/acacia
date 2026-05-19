namespace Acacia.Engine;

/// <summary>Controls how the cursor image is rendered.</summary>
public enum CursorMode : byte
{
    /// <summary>Use hardware cursor when supported (OS composites at monitor refresh rate).</summary>
    Auto = 0,
    /// <summary>Always render cursor as a screen-space sprite (engine draws it).</summary>
    ForceSoftware = 1,
}
