using Acacia.Engine.Serialization;

namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Color space used by the rendering pipeline.</summary>
public enum ColorSpace
{
    Linear,
    Gamma,
}
#endif

/// <summary>Project-wide player configuration contributed by enabled engine packages.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("player")]
public class PlayerSettingsAsset : AcaciaDataAsset
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Default window width in pixels.</summary>
    public int default_width = 1920;

    /// <summary>Default window height in pixels.</summary>
    public int default_height = 1080;

    /// <summary>Fullscreen mode for the application window.</summary>
    public WindowMode fullscreen_mode = WindowMode.Windowed;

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
    public ColorSpace color_space = ColorSpace.Linear;
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>Whether the cursor is visible by default.</summary>
    public bool default_cursor_visible = true;

    /// <summary>Default cursor lock mode.</summary>
    public CursorLockMode default_cursor_lock_mode = CursorLockMode.None;
#endif
}
