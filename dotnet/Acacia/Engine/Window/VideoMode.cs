namespace Acacia.Engine.Window;

/// <summary>
/// A resolution and refresh rate a monitor can be switched to for exclusive fullscreen: its size in physical pixels
/// and its refresh rate in millihertz, so 59.94 Hz is 59940.
/// </summary>
public readonly record struct VideoMode(int Width, int Height, int RefreshRateMillihertz);
