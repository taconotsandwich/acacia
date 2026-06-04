using System.Numerics;

namespace Acacia.Engine;

/// <summary>Discriminant for material alpha blending modes.</summary>
public enum AlphaMode : byte
{
    Opaque = 0,
    Cutoff = 1,
    Blend = 2,
}

internal enum MaterialPipelineKind : byte
{
    Unlit = 0,
    Lit = 1,
    Pbr = 2,
    Stylized = 3,
}

/// <summary>
/// Abstract base class for materials. Wraps a material UUID stored in the
/// Rust MaterialStore, accessed via lo/hi u64 halves across FFI.
/// </summary>
public abstract class Material
{
    internal readonly ulong IdLo;
    internal readonly ulong IdHi;

    internal Material(ulong idLo, ulong idHi)
    {
        IdLo = idLo;
        IdHi = idHi;
    }

    /// <summary>Whether this material exists in the MaterialStore.</summary>
    public bool Exists => NativeMethods.acacia_material_exists(IdLo, IdHi) != 0;

    /// <summary>The material base color.</summary>
    public Color BaseColor
    {
        get
        {
            unsafe
            {
                float r, g, b, a;
                ThrowIfFailed(NativeMethods.acacia_material_get_color(
                    IdLo,
                    IdHi,
                    (nint)(&r),
                    (nint)(&g),
                    (nint)(&b),
                    (nint)(&a)));
                return new Color(r, g, b, a);
            }
        }
        set
        {
            ThrowIfFailed(NativeMethods.acacia_material_set_color(IdLo, IdHi, value.R, value.G, value.B, value.A));
        }
    }

    /// <summary>The shared texture asset sampled by Unlit and Lit materials.</summary>
    public AssetRef<TextureAsset> BaseTextureAsset
    {
        get
        {
            unsafe
            {
                byte* assetId = stackalloc byte[16];
                ThrowIfFailed(NativeMethods.acacia_material_get_base_texture(IdLo, IdHi, (nint)assetId));
                return AssetRef<TextureAsset>.From(AssetId.From(UuidConvert.FromBigEndian(assetId)));
            }
        }
        set
        {
            unsafe
            {
                byte* assetId = stackalloc byte[16];
                UuidConvert.ToBigEndian(value.Id.Value, assetId);
                ThrowIfFailed(NativeMethods.acacia_material_set_base_texture(IdLo, IdHi, (nint)assetId));
            }
        }
    }

    /// <summary>The runtime Texture2D sampled by Unlit and Lit materials.</summary>
    public Texture2D? RuntimeBaseTexture
    {
        get
        {
            unsafe
            {
                ulong handle;
                ThrowIfFailed(NativeMethods.acacia_material_get_base_runtime_texture(
                    IdLo,
                    IdHi,
                    (nint)(&handle)));
                return handle == 0 ? null : Texture2D.WrapBorrowed(handle);
            }
        }
        set
        {
            ThrowIfFailed(NativeMethods.acacia_material_set_base_runtime_texture(
                IdLo,
                IdHi,
                value?.Handle ?? 0));
        }
    }

    /// <summary>The alpha blending mode of this material.</summary>
    public AlphaMode AlphaMode
    {
        get
        {
            unsafe
            {
                byte mode;
                float cutoff;
                ThrowIfFailed(NativeMethods.acacia_material_get_alpha_mode(IdLo, IdHi, (nint)(&mode), (nint)(&cutoff)));
                return (AlphaMode)mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_material_set_alpha_mode(IdLo, IdHi, (byte)value, AlphaCutoff));
        }
    }

    /// <summary>The alpha cutoff threshold, used when <see cref="AlphaMode"/> is <see cref="AlphaMode.Cutoff"/>.</summary>
    public float AlphaCutoff
    {
        get
        {
            unsafe
            {
                byte mode;
                float cutoff;
                ThrowIfFailed(NativeMethods.acacia_material_get_alpha_mode(IdLo, IdHi, (nint)(&mode), (nint)(&cutoff)));
                return cutoff;
            }
        }
        set
        {
            unsafe
            {
                byte mode;
                float cutoff;
                ThrowIfFailed(NativeMethods.acacia_material_get_alpha_mode(IdLo, IdHi, (nint)(&mode), (nint)(&cutoff)));
                ThrowIfFailed(NativeMethods.acacia_material_set_alpha_mode(IdLo, IdHi, mode, value));
            }
        }
    }

    /// <summary>UV tiling multiplier applied to material texture coordinates.</summary>
    public Vector2 Tiling
    {
        get
        {
            unsafe
            {
                float x, y;
                ThrowIfFailed(NativeMethods.acacia_material_get_tiling(IdLo, IdHi, (nint)(&x), (nint)(&y)));
                return new Vector2(x, y);
            }
        }
        set
        {
            ThrowIfFailed(NativeMethods.acacia_material_set_tiling(IdLo, IdHi, value.X, value.Y));
        }
    }

    /// <summary>UV offset applied to material texture coordinates.</summary>
    public Vector2 Offset
    {
        get
        {
            unsafe
            {
                float x, y;
                ThrowIfFailed(NativeMethods.acacia_material_get_offset(IdLo, IdHi, (nint)(&x), (nint)(&y)));
                return new Vector2(x, y);
            }
        }
        set
        {
            ThrowIfFailed(NativeMethods.acacia_material_set_offset(IdLo, IdHi, value.X, value.Y));
        }
    }

    /// <summary>Remove this material from the MaterialStore.</summary>
    public void Destroy()
    {
        ThrowIfFailed(NativeMethods.acacia_material_destroy(IdLo, IdHi));
    }

    internal static unsafe Material Wrap(ulong lo, ulong hi)
    {
        if (NativeMethods.acacia_material_exists(lo, hi) == 0)
            return new MaterialHandle(lo, hi);

        byte kind;
        ThrowIfFailed(NativeMethods.acacia_material_get_pipeline_kind(lo, hi, (nint)(&kind)));

        return (MaterialPipelineKind)kind switch
        {
            MaterialPipelineKind.Unlit => new UnlitMaterial(lo, hi),
            MaterialPipelineKind.Lit => new LitMaterial(lo, hi),
            MaterialPipelineKind.Pbr => new PbrMaterial(lo, hi),
            MaterialPipelineKind.Stylized => new StylizedMaterial(lo, hi),
            _ => throw new InvalidOperationException($"Unknown material pipeline kind {kind}."),
        };
    }

    /// <summary>
    /// Convert a .NET Guid to the lo/hi u64 pair that matches
    /// Rust's uuid::Uuid::as_u128() big-endian layout.
    /// </summary>
    internal static unsafe (ulong lo, ulong hi) GuidToLoHi(Guid guid)
    {
        byte* buf = stackalloc byte[16];
        UuidConvert.ToBigEndian(guid, buf);
        ulong hi = 0;
        ulong lo = 0;
        for (int i = 0; i < 8; i++)
        {
            hi = (hi << 8) | buf[i];
            lo = (lo << 8) | buf[i + 8];
        }
        return (lo, hi);
    }

    internal static unsafe System.Guid LoHiToGuid(ulong lo, ulong hi)
    {
        byte* buf = stackalloc byte[16];
        for (int i = 7; i >= 0; i--)
        {
            buf[i] = (byte)(hi & 0xFF); hi >>= 8;
            buf[i + 8] = (byte)(lo & 0xFF); lo >>= 8;
        }
        return UuidConvert.FromBigEndian(buf);
    }

    internal static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native material call failed", status));
    }

    private sealed class MaterialHandle : Material
    {
        internal MaterialHandle(ulong idLo, ulong idHi) : base(idLo, idHi) { }
    }
}
