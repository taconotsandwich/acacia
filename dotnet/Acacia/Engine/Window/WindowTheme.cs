namespace Acacia.Engine.Window;

/// <summary>The look of a window's frame and system controls.</summary>
public enum WindowTheme : byte
{
    /// <summary>The look the operating system gives its own windows, followed as it changes.</summary>
    System = 0,

    /// <summary>A light frame and controls.</summary>
    Light = 1,

    /// <summary>A dark frame and controls.</summary>
    Dark = 2,
}
