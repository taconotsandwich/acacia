#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// The frame-wide graphics options a game sets at runtime, such as from its options menu, over what its render
/// pipeline settings and quality level author, and GPU operations such as texture blitting. Nothing saves the
/// options: a game applies its saved choices through them, usually in <c>Awake</c>.
/// </summary>
public static class Graphics
{
    internal static GraphicsRuntimeInfo RuntimeInfo => GraphicsRuntimeInfoJson.Load();

    /// <summary>
    /// The scale of the cameras' viewport-sized render targets against their outputs, or <c>null</c> when the
    /// render pipeline settings and the quality level choose it. A set scale holds at every quality level from
    /// the next frame. A renderer's composite brings the scaled targets to the output's size; targets sized to the
    /// output, the output among them, keep its size, and scene captures draw at 1. A scale that sizes a target past
    /// the widest texture the device draws is drawn lowered to that width, keeping the output's aspect, and this
    /// property keeps the scale set.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The scale is not finite or not above zero.</exception>
    public static float? RenderScale
    {
        get
        {
            unsafe
            {
                float scale;
                ThrowIfFailed(
                    NativeMethods.acacia_graphics_get_render_scale((nint)(&scale)),
                    "Failed to read the render scale"
                );
                return scale == 0f ? null : scale;
            }
        }
        set
        {
            if (value is { } scale && (!float.IsFinite(scale) || scale <= 0f))
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    scale,
                    "The render scale must be finite and greater than zero."
                );
            ThrowIfFailed(
                NativeMethods.acacia_graphics_set_render_scale(value ?? 0f),
                "Failed to set the render scale"
            );
        }
    }

    /// <summary>
    /// How many samples multisample anti-aliasing takes of each pixel, or <c>null</c> when the render pipeline
    /// settings and the quality level choose it. A set count holds at every quality level from the next frame.
    /// Only the targets a pass draws together with depth take the samples: passes without depth, such as a 2D
    /// renderer's sprites and the screen overlay UI, draw single-sampled. A count the device lacks for a render
    /// target format is drawn as the highest it has below it, down to one sample, and this property keeps the
    /// count set.
    /// </summary>
    public static MsaaSampleCount? MsaaSampleCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_graphics_get_msaa_sample_count((nint)(&count)),
                    "Failed to read the MSAA sample count"
                );
                return count == 0 ? null : (MsaaSampleCount)count;
            }
        }
        set
        {
            if (value is { } count)
                EnumGuards.ThrowIfUndefined(count, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_graphics_set_msaa_sample_count(value is { } samples ? (uint)samples : 0u),
                "Failed to set the MSAA sample count"
            );
        }
    }

    /// <summary>
    /// How bright the post composite shows what it draws: it raises each colour it blits to an output to the
    /// power <c>1 / Brightness</c>, so black and white stay and the mid-tones lift above 1 and fall below it. 1
    /// shows it as drawn. It does not reach what draws into the output without that blit: a renderer without the
    /// composite (lit 2D among them), the screen overlay UI a renderer without depth draws after it, and blits
    /// with a material or a tint; a game without the post package has no composite.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The brightness is not finite or not above zero.</exception>
    public static float Brightness
    {
        get
        {
            unsafe
            {
                float brightness;
                ThrowIfFailed(
                    NativeMethods.acacia_graphics_get_brightness((nint)(&brightness)),
                    "Failed to read the brightness"
                );
                return brightness;
            }
        }
        set
        {
            if (!float.IsFinite(value) || value <= 0f)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "The brightness must be finite and greater than zero."
                );
            ThrowIfFailed(NativeMethods.acacia_graphics_set_brightness(value), "Failed to set the brightness");
        }
    }

    /// <summary>
    /// Blit a source RuntimeTexture into a destination RenderTexture.
    /// </summary>
    public static void Blit(RuntimeTexture source, RenderTexture dest)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(dest);
        ThrowIfFailed(NativeMethods.acacia_graphics_blit(source.Handle, dest.Handle), "Graphics.Blit failed");
    }

    private static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }
}
