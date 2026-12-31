namespace Acacia.Engine.Window;

/// <summary>
/// How far in from each edge the platform leaves a window free to draw, in physical pixels, the space the window's
/// size is stated in. What a notch, a rounded corner, a home indicator or a system bar covers lies outside it.
/// </summary>
public readonly record struct WindowSafeArea(float Top, float Right, float Bottom, float Left)
{
    /// <summary>A window nothing is drawn over: zero on every side.</summary>
    public static WindowSafeArea None => default;
}
