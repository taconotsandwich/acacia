namespace Acacia.Engine.Window;

/// <summary>
/// The way a window's screen is turned, named by where the top edge of the device points as the user holds it.
/// </summary>
public enum ScreenOrientation : byte
{
    /// <summary>Upright: taller than wide, the device's top edge up.</summary>
    Portrait = 0,

    /// <summary>Taller than wide, the device's top edge down.</summary>
    PortraitUpsideDown = 1,

    /// <summary>
    /// Wider than tall, the device turned a quarter counter-clockwise from portrait, so its top edge points left.
    /// </summary>
    LandscapeLeft = 2,

    /// <summary>
    /// Wider than tall, the device turned a quarter clockwise from portrait, so its top edge points right.
    /// </summary>
    LandscapeRight = 3,
}
