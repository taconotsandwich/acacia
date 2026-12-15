namespace Acacia.Engine.UI;

/// <summary>
/// Render mode for a UICanvas component. Controls how the canvas is
/// composited into the final frame.
/// </summary>
public enum RenderMode : byte
{
    ScreenSpaceOverlay = 0,
    ScreenSpaceCamera = 1,
    WorldSpace = 2,
}
