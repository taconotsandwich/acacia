#nullable enable

using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// A 2D point light that emits in all directions from a single world-space
/// position. Attenuates over distance according to <see cref="Range"/> and
/// <see cref="Falloff"/>.
///
/// Corresponds to the Rust <c>PointLight2D</c> component in
/// <c>crates/acacia-light2d/src/components.rs</c>.
/// </summary>
public sealed partial class PointLight2D : Component2D
{
    internal PointLight2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    private unsafe FfiPointLight2D ReadData()
    {
        FfiPointLight2D data;
        ThrowIfFailed(NativeMethods.acacia_point_light2d_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiPointLight2D data)
    {
        Light2DException.ThrowIfFailed(
            NativeMethods.acacia_point_light2d_set(Entity, (nint)(&data)),
            "Native PointLight2D call failed"
        );
    }

    /// <summary>Light color, encoded in sRGB; the alpha is ignored.</summary>
    public Color Color
    {
        get
        {
            var data = ReadData();
            return new Color(data.ColorR, data.ColorG, data.ColorB);
        }
        set
        {
            var data = ReadData();
            data.ColorR = value.R;
            data.ColorG = value.G;
            data.ColorB = value.B;
            WriteData(data);
        }
    }

    /// <summary>Linear intensity multiplier.</summary>
    public float Intensity
    {
        get => ReadData().Intensity;
        set
        {
            var data = ReadData();
            data.Intensity = value;
            WriteData(data);
        }
    }

    /// <summary>Attenuation cutoff distance in world units.</summary>
    public float Range
    {
        get => ReadData().Range;
        set
        {
            var data = ReadData();
            data.Range = value;
            WriteData(data);
        }
    }

    /// <summary>Falloff exponent: 1.0 = linear, 2.0 = quadratic.</summary>
    public float Falloff
    {
        get => ReadData().Falloff;
        set
        {
            var data = ReadData();
            data.Falloff = value;
            WriteData(data);
        }
    }

    /// <summary>Discrete attenuation band count: 0 for continuous falloff, or 1+ for quantized bands.</summary>
    public int FalloffBands
    {
        get => checked((int)ReadData().FalloffBands);
        set
        {
            ArgumentOutOfRangeException.ThrowIfNegative(value);
            var data = ReadData();
            data.FalloffBands = (uint)value;
            WriteData(data);
        }
    }

    /// <summary>Ordered 4x4 Bayer dithering strength across falloff band transitions (0..=1).</summary>
    public float Dither
    {
        get => ReadData().Dither;
        set
        {
            var data = ReadData();
            data.Dither = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Whether this point light casts 2D shadows and takes one of the 16 shadow-map slots
    /// shared by point and spot lights. Set to <c>false</c> to free the slot for other 2D lights.
    /// </summary>
    public bool CastsShadows
    {
        get => ReadData().CastsShadows != 0;
        set
        {
            var data = ReadData();
            data.CastsShadows = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>
    /// Shadow occlusion strength in 0..=1 (0 = no darkening, 1 = full shadow).
    /// Strength 0 keeps the light's shadow-map slot; turn <see cref="CastsShadows"/> off to free it.
    /// </summary>
    public float ShadowStrength
    {
        get => ReadData().ShadowStrength;
        set
        {
            var data = ReadData();
            data.ShadowStrength = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Angular shadow edge softness in 0..=1 (not a size in pixels or world units).
    /// The penumbra widens with distance from the light: 0 uses the hard single-sample edge
    /// and 1 is the widest, about 8 degrees to each side.
    /// </summary>
    public float ShadowSoftness
    {
        get => ReadData().ShadowSoftness;
        set
        {
            var data = ReadData();
            data.ShadowSoftness = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Sort layers this light affects, stored sorted by ascending index and deduplicated.
    /// An empty list lights every sort layer.
    /// Custom sprite shaders mask the lit normal/layer attachment, so their pixels keep the
    /// sort layer of any lit pixel drawn beneath them and fall back to sort layer 0 only over
    /// empty background.
    /// </summary>
    public unsafe IReadOnlyList<SortLayer> TargetSortLayers
    {
        get
        {
            FfiPointLight2D data = ReadData();
            return TargetSortLayerMask.Read(data.TargetSortLayers);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            FfiPointLight2D data = ReadData();
            TargetSortLayerMask.Write(data.TargetSortLayers, value);
            WriteData(data);
        }
    }

    /// <summary>
    /// The texture that shapes this light, or <see cref="TextureRef.Empty"/> for none. Its color times its
    /// alpha scales the light over the square the range spans around the light, and the square turns with
    /// the node. Any reference is taken: one that names no live texture shapes nothing.
    /// </summary>
    public TextureRef Cookie
    {
        get
        {
            unsafe
            {
                return TextureRef.FromFfi(ReadData().Cookie);
            }
        }
        set
        {
            var data = ReadData();
            unsafe
            {
                data.Cookie = value.ToFfi();
            }
            WriteData(data);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native PointLight2D call failed", status));
    }
}
