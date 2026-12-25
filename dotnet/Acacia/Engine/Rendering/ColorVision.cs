#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// The color vision filter a game sets at runtime, such as from its options menu, over the one its render pipeline
/// settings author (<see cref="AcaciaRenderPipelineAsset.ColorVisionMode"/> and the asset's other color vision
/// settings): which deficiency it simulates or corrects for, and how strongly. From the next frame, each frame a
/// player sees in a window or the editor's game view is drawn through it once, the scene and the UI alike; render
/// textures, editor viewports and thumbnails are drawn as they are. Nothing saves the options: a game applies its
/// saved choices through them, usually in <c>Awake</c>, and applying the project settings again keeps them.
/// </summary>
public static class ColorVision
{
    /// <summary>
    /// The deficiency the filter simulates or corrects for, or <c>null</c> for the one the render pipeline settings
    /// author.
    /// </summary>
    public static ColorVisionDeficiency? Deficiency
    {
        get
        {
            unsafe
            {
                int deficiency;
                ThrowIfFailed(
                    NativeMethods.acacia_color_vision_get_deficiency((nint)(&deficiency)),
                    "Failed to read the color vision deficiency"
                );
                return deficiency < 0 ? null : (ColorVisionDeficiency)deficiency;
            }
        }
        set
        {
            if (value is { } deficiency)
                EnumGuards.ThrowIfUndefined(deficiency, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_color_vision_set_deficiency(value is { } set ? (int)set : -1),
                "Failed to set the color vision deficiency"
            );
        }
    }

    /// <summary>
    /// What the filter does to each frame: nothing, simulate the deficiency, or correct for it; or <c>null</c> for
    /// what the render pipeline settings author.
    /// </summary>
    public static ColorVisionMode? Mode
    {
        get
        {
            unsafe
            {
                int mode;
                ThrowIfFailed(
                    NativeMethods.acacia_color_vision_get_mode((nint)(&mode)),
                    "Failed to read the color vision mode"
                );
                return mode < 0 ? null : (ColorVisionMode)mode;
            }
        }
        set
        {
            if (value is { } mode)
                EnumGuards.ThrowIfUndefined(mode, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_color_vision_set_mode(value is { } set ? (int)set : -1),
                "Failed to set the color vision mode"
            );
        }
    }

    /// <summary>
    /// How strong the deficiency is, from 0 for normal color vision to 1 for none of the cone, or <c>null</c> for
    /// the strength the render pipeline settings author.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The strength is not from 0 to 1.</exception>
    public static float? Strength
    {
        get
        {
            unsafe
            {
                float strength;
                ThrowIfFailed(
                    NativeMethods.acacia_color_vision_get_strength((nint)(&strength)),
                    "Failed to read the color vision strength"
                );
                return strength < 0f ? null : strength;
            }
        }
        set
        {
            if (value is { } strength && !(strength >= 0f && strength <= 1f))
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    strength,
                    "The color vision strength must be from 0 to 1."
                );
            ThrowIfFailed(
                NativeMethods.acacia_color_vision_set_strength(value ?? -1f),
                "Failed to set the color vision strength"
            );
        }
    }

    private static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }
}
