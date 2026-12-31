namespace Acacia.Engine.Window;

/// <summary>A set of <see cref="ScreenOrientation"/>s: the ways a window lets its screen turn.</summary>
[Flags]
public enum ScreenOrientations : byte
{
    /// <summary>No orientation. A window refuses it as the set it may turn to.</summary>
    None = 0,

    /// <summary><see cref="ScreenOrientation.Portrait"/>.</summary>
    Portrait = 1,

    /// <summary><see cref="ScreenOrientation.PortraitUpsideDown"/>.</summary>
    PortraitUpsideDown = 2,

    /// <summary><see cref="ScreenOrientation.LandscapeLeft"/>.</summary>
    LandscapeLeft = 4,

    /// <summary><see cref="ScreenOrientation.LandscapeRight"/>.</summary>
    LandscapeRight = 8,

    /// <summary>Every orientation: the screen turns freely.</summary>
    All = 15,
}
