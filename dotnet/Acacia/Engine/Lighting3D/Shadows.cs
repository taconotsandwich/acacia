#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>
/// The shadow options a game sets at runtime, such as from its options menu, over the shadow settings of the
/// renderer its 3D cameras draw with. An option left <c>null</c> is the renderer's setting; one that is set
/// replaces it from the next frame, under each camera's own overrides. A quality fills only the settings the
/// renderer leaves unset, as the renderer's own quality does. Nothing saves the options: a game applies its saved
/// choices through them, usually in <c>Awake</c>.
/// </summary>
public static class Shadows
{
    /// <summary>The shadow quality, or <c>null</c> for the renderer's.</summary>
    public static ShadowQuality? Quality
    {
        get
        {
            int quality = ReadInt(NativeMethods.acacia_shadows_get_quality, "Failed to read the shadow quality");
            return quality < 0 ? null : (ShadowQuality)quality;
        }
        set
        {
            if (value is { } quality)
                EnumGuards.ThrowIfUndefined(quality, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_shadows_set_quality(value is { } set ? (int)set : -1),
                "Failed to set the shadow quality"
            );
        }
    }

    /// <summary>
    /// The width and height in texels of the shadow atlas, or <c>null</c> for the renderer's. A size past the widest
    /// texture the device draws is drawn at that width, and this property keeps the size set.
    /// </summary>
    /// <exception cref="ShadowsException">The size is below 1.</exception>
    public static int? AtlasSize
    {
        get
        {
            uint size = ReadUInt(NativeMethods.acacia_shadows_get_atlas_size, "Failed to read the shadow atlas size");
            return size == 0 ? null : checked((int)size);
        }
        set
        {
            if (value is < 1)
                throw new ShadowsException(
                    ShadowsError.InvalidAtlasSize,
                    $"The atlas size must be at least 1, found {value}."
                );
            ThrowIfFailed(
                NativeMethods.acacia_shadows_set_atlas_size(value is { } size ? (uint)size : 0),
                "Failed to set the shadow atlas size"
            );
        }
    }

    /// <summary>
    /// How many cascades the directional shadows split the view into, or <c>null</c> for the renderer's.
    /// </summary>
    /// <exception cref="ShadowsException">The count is outside 1 to 4.</exception>
    public static int? CascadeCount
    {
        get
        {
            uint count = ReadUInt(
                NativeMethods.acacia_shadows_get_cascade_count,
                "Failed to read the shadow cascade count"
            );
            return count == 0 ? null : (int)count;
        }
        set
        {
            if (value is < 1 or > 4)
                throw new ShadowsException(
                    ShadowsError.InvalidCascadeCount,
                    $"The cascade count must be from 1 to 4, found {value}."
                );
            ThrowIfFailed(
                NativeMethods.acacia_shadows_set_cascade_count(value is { } count ? (uint)count : 0),
                "Failed to set the shadow cascade count"
            );
        }
    }

    /// <summary>How shadow maps are filtered, or <c>null</c> for the renderer's filter.</summary>
    public static ShadowFilter? Filter
    {
        get
        {
            int filter = ReadInt(NativeMethods.acacia_shadows_get_filter, "Failed to read the shadow filter");
            return filter < 0 ? null : (ShadowFilter)filter;
        }
        set
        {
            if (value is { } filter)
                EnumGuards.ThrowIfUndefined(filter, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_shadows_set_filter(value is { } set ? (int)set : -1),
                "Failed to set the shadow filter"
            );
        }
    }

    private static unsafe int ReadInt(Func<nint, StatusCode> get, string context)
    {
        int value;
        ThrowIfFailed(get((nint)(&value)), context);
        return value;
    }

    private static unsafe uint ReadUInt(Func<nint, StatusCode> get, string context)
    {
        uint value;
        ThrowIfFailed(get((nint)(&value)), context);
        return value;
    }

    private static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }
}
