using Acacia.Engine.Serialization;

namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
/// <summary>Fullscreen mode for the application window.</summary>
public enum FullscreenMode
{
    Windowed,
    Borderless,
    Exclusive,
}
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Color space used by the rendering pipeline.</summary>
public enum ColorSpaceMode
{
    Linear,
    Gamma,
}
#endif

/// <summary>Project-wide player configuration contributed by enabled engine packages.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("player")]
public class PlayerSettings : AcaciaData
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Default window width in pixels.</summary>
    public int default_width = 1920;

    /// <summary>Default window height in pixels.</summary>
    public int default_height = 1080;

    /// <summary>Fullscreen mode for the application window.</summary>
    public FullscreenMode fullscreen_mode = FullscreenMode.Windowed;

    /// <summary>Whether the window is resizable.</summary>
    public bool resizable = true;

    /// <summary>Whether vertical sync is enabled.</summary>
    public bool vsync = true;

    /// <summary>Target frame rate. -1 means unlimited.</summary>
    public int target_frame_rate = -1;

    /// <summary>Whether gameplay update phases run continuously or on demand.</summary>
    public FrameUpdateMode frame_update_mode = FrameUpdateMode.Continuous;

    /// <summary>Whether rendering runs continuously or on demand.</summary>
    public FrameRenderMode frame_render_mode = FrameRenderMode.Continuous;

    /// <summary>Whether the application continues running when the window loses focus.</summary>
    public bool run_in_background = true;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    /// <summary>Color space used by the rendering pipeline.</summary>
    public ColorSpaceMode color_space = ColorSpaceMode.Linear;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Whether the cursor is visible by default.</summary>
    public bool default_cursor_visible = true;

    /// <summary>Default cursor lock mode.</summary>
    public CursorLockMode default_cursor_lock_mode = CursorLockMode.None;
#endif
}
