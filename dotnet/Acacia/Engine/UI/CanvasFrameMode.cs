namespace Acacia.Engine.UI;

/// <summary>
/// Which rectangle a <see cref="RenderMode.ScreenSpaceOverlay"/> <see cref="UICanvas"/>
/// frames itself into.
/// </summary>
public enum CanvasFrameMode : byte
{
    /// <summary>Cover the whole target window, including any letterbox or pillarbox bars.</summary>
    Window = 0,

    /// <summary>
    /// Frame inside the viewport of <see cref="UICanvas.TargetCamera"/>, or the window's main
    /// camera when unset. Uses the full window when no valid window camera applies.
    /// </summary>
    CameraFrame = 1,
}
