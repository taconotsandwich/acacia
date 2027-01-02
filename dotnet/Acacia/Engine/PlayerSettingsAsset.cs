using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
using Acacia.Engine.Window;
#endif

namespace Acacia.Engine;

/// <summary>Project-wide player configuration contributed by enabled engine packages.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("player")]
[AssetCatalogType("acacia.app.playersettings")]
public sealed class PlayerSettingsAsset : AcaciaDataAsset
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Default window width in pixels.</summary>
    public int DefaultWidth = 1920;

    /// <summary>Default window height in pixels.</summary>
    public int DefaultHeight = 1080;

    /// <summary>Fullscreen mode for the application window.</summary>
    public WindowMode FullscreenMode = WindowMode.Windowed;

    /// <summary>Whether the window is resizable.</summary>
    public bool Resizable = true;

    /// <summary>How the window's frames reach the display.</summary>
    public PresentMode PresentMode = PresentMode.On;

    /// <summary>Target frame rate. -1 means unlimited.</summary>
    public int TargetFrameRate = -1;

    /// <summary>Whether gameplay update phases run continuously or on demand.</summary>
    public FrameUpdateMode FrameUpdateMode = FrameUpdateMode.Continuous;

    /// <summary>Whether rendering runs continuously or on demand.</summary>
    public FrameRenderMode FrameRenderMode = FrameRenderMode.Continuous;

    /// <summary>Whether the application continues running when the window loses focus.</summary>
    public bool RunInBackground = true;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    /// <summary>Color space used by the rendering pipeline.</summary>
    public ColorSpace ColorSpace = ColorSpace.Linear;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Whether the cursor is visible by default.</summary>
    public bool DefaultCursorVisible = true;

    /// <summary>Default cursor lock mode.</summary>
    public CursorLockMode DefaultCursorLockMode = CursorLockMode.None;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
    /// <summary>
    /// How many times its initial size UI text starts at where the player's system setting is not followed or not
    /// reported.
    /// </summary>
    public float DefaultTextScale = 1f;

    /// <summary>Whether UI text follows the text size the player set for every app.</summary>
    public bool FollowSystemTextScale = true;

    /// <summary>
    /// Whether UI motion starts reduced where the player's system setting is not followed or not reported.
    /// </summary>
    public bool DefaultReducedMotion;

    /// <summary>Whether UI motion follows the player's system-wide reduced-motion setting.</summary>
    public bool FollowSystemReducedMotion = true;
#endif
}
