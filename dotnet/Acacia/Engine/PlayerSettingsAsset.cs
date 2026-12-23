using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
using Acacia.Engine.Window;
#endif

namespace Acacia.Engine;

/// <summary>Project-wide player configuration contributed by enabled engine packages.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("player")]
public class PlayerSettingsAsset : AcaciaDataAsset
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
}
