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
    /// The multisample count the cameras actually draw with after the engine lowers any requested count the active
    /// device lacks for the render target formats, or <c>null</c> when no render target settings exist in the world.
    /// </summary>
    public static MsaaSampleCount? ActiveMsaaSampleCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_graphics_get_active_msaa_sample_count((nint)(&count)),
                    "Failed to read the active MSAA sample count"
                );
                return count == 0 ? null : (MsaaSampleCount)count;
            }
        }
    }

    /// <summary>
    /// Curated GPU resource and compute dispatch limits reported by the active graphics device, or <c>null</c> when
    /// no graphics device exists in the world.
    /// </summary>
    public static GraphicsDeviceLimits? DeviceLimits
    {
        get
        {
            unsafe
            {
                FfiGraphicsDeviceLimits raw;
                StatusCode status = NativeMethods.acacia_graphics_get_device_limits((nint)(&raw));
                if (status == StatusCode.NotReady)
                    return null;
                ThrowIfFailed(status, "Failed to read the graphics device limits");
                return GraphicsDeviceLimits.FromFfi(raw);
            }
        }
    }

    /// <summary>
    /// How bright each frame a player sees is shown: from the next frame, the output stage raises each colour of
    /// the finished frame of a window or the editor's game view to the power <c>1 / Brightness</c>, so black and
    /// white stay and the mid-tones lift above 1 and fall below it. 1 shows it as drawn. It reaches everything
    /// drawn into the frame, every camera, overlay, 2D light and pass alike, once; render textures, editor
    /// viewports and thumbnails are drawn as they are.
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
    /// The index of the <see cref="AcaciaRenderPipelineAsset.QualityLevels"/> entry set for the cameras, or null
    /// while automatic selection picks the highest level the device's capabilities meet, and the asset's own
    /// settings when it meets none. Setting it draws at that level from the start of the next frame; setting
    /// null returns to automatic selection.
    /// </summary>
    public static int? QualityLevel
    {
        get
        {
            int level = NativeMethods.acacia_graphics_get_quality_level();
            return level < 0 ? null : level;
        }
        set
        {
            if (value is < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "QualityLevel cannot be negative.");
            ThrowIfFailed(
                NativeMethods.acacia_graphics_set_quality_level(value ?? -1),
                $"Failed to set the render quality level to {value?.ToString() ?? "automatic"}"
            );
        }
    }

    /// <summary>
    /// Blit a source texture into a destination <see cref="RuntimeRenderTexture"/> on the GPU.
    /// Runs immediately so subsequent dispatches and readbacks observe the new pixels.
    /// </summary>
    /// <remarks>
    /// The source texture's format governs how its texels are sampled and the destination's
    /// format governs how they are written, matching a render-graph blit. Blitting a linear
    /// <see cref="TextureFormat.Rgba8Unorm"/> source into an sRGB render texture therefore
    /// encodes the linear samples as sRGB and produces brighter pixels than a raw byte copy.
    /// </remarks>
    /// <exception cref="ArgumentNullException"><paramref name="dest"/> is <c>null</c>.</exception>
    /// <exception cref="ArgumentException">
    /// <paramref name="source"/> is <see cref="TextureRef.Empty"/> or names <paramref name="dest"/>.
    /// </exception>
    public static void Blit(TextureRef source, RuntimeRenderTexture dest)
    {
        ArgumentNullException.ThrowIfNull(dest);
        if (source.IsEmpty)
            throw new ArgumentException("Blit source texture reference cannot be empty.", nameof(source));
        FfiTextureRef rawSource = source.ToFfi();
        ulong destHandle = dest.Handle;
        if (source.Kind == TextureKind.RuntimeRenderTexture && rawSource.Handle == destHandle)
            throw new ArgumentException(
                "Blit source and destination cannot be the same RuntimeRenderTexture.",
                nameof(source)
            );
        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_graphics_blit((nint)(&rawSource), destHandle), "Graphics.Blit failed");
        }
    }

    private static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }
}
