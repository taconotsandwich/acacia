#nullable enable
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

/// <summary>A single sprite frame inside a <see cref="TextureAtlasAsset"/>.</summary>
[AssetCatalogType("acacia.render2d.sprite")]
public sealed class SpriteAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal SpriteAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>The parent <see cref="TextureAtlasAsset"/> this sprite frames.</summary>
    public unsafe AssetRef<TextureAtlasAsset> Atlas
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            StatusCode status = NativeMethods.acacia_sprite_atlas_id(Handle, (IntPtr)idBytes);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return AssetRef<TextureAtlasAsset>.From(
                AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
            );
        }
    }

    /// <summary>Pixel rectangle of this frame within its atlas texture.</summary>
    public unsafe Rect Rect
    {
        get
        {
            float x,
                y,
                width,
                height;
            StatusCode status = NativeMethods.acacia_sprite_rect(
                Handle,
                (nint)(&x),
                (nint)(&y),
                (nint)(&width),
                (nint)(&height)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return new Rect(x, y, width, height);
        }
    }

    /// <summary>Optional trimmed inner pixel rectangle when transparent margins were stripped.</summary>
    public unsafe Rect? TrimRect
    {
        get
        {
            byte has;
            float x,
                y,
                width,
                height;
            StatusCode status = NativeMethods.acacia_sprite_trim_rect(
                Handle,
                (nint)(&has),
                (nint)(&x),
                (nint)(&y),
                (nint)(&width),
                (nint)(&height)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return has == 0 ? null : new Rect(x, y, width, height);
        }
    }

    /// <summary>
    /// Normalized pivot in <c>[0, 1]</c> over <see cref="Rect"/>, where <c>(0.5, 0.5)</c> is centered.
    /// </summary>
    public unsafe Vector2 Pivot
    {
        get
        {
            Vec2 pivot;
            StatusCode status = NativeMethods.acacia_sprite_pivot(Handle, (nint)(&pivot));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return new Vector2(pivot.X, pivot.Y);
        }
    }

    /// <summary>Importer-baked pixels-per-unit scaling factor.</summary>
    public float PixelsPerUnit
    {
        get
        {
            float value = NativeMethods.acacia_sprite_pixels_per_unit(Handle);
            if (!float.IsFinite(value) || value <= 0f)
                throw new InvalidOperationException("Sprite is not loaded.");
            return value;
        }
    }

    /// <summary>Optional 9-slice border insets <c>(left, bottom, right, top)</c> in pixels.</summary>
    public unsafe Vector4? Border
    {
        get
        {
            byte has;
            float left,
                bottom,
                right,
                top;
            StatusCode status = NativeMethods.acacia_sprite_border(
                Handle,
                (nint)(&has),
                (nint)(&left),
                (nint)(&bottom),
                (nint)(&right),
                (nint)(&top)
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return has == 0 ? null : new Vector4(left, bottom, right, top);
        }
    }

    /// <summary>Whether the sprite texture uses premultiplied alpha.</summary>
    public unsafe bool Premultiplied
    {
        get
        {
            byte raw;
            StatusCode status = NativeMethods.acacia_sprite_premultiplied(Handle, (nint)(&raw));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            return raw != 0;
        }
    }

    /// <summary>Sampler filter mode baked into this sprite.</summary>
    public unsafe FilterMode Filter
    {
        get
        {
            byte raw;
            StatusCode status = NativeMethods.acacia_sprite_filter(Handle, (nint)(&raw));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            var mode = (FilterMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(Filter));
            return mode;
        }
    }

    /// <summary>Sampler wrap mode baked into this sprite.</summary>
    public unsafe TextureWrapMode Wrap
    {
        get
        {
            byte raw;
            StatusCode status = NativeMethods.acacia_sprite_wrap(Handle, (nint)(&raw));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Sprite is not loaded", status));
            var mode = (TextureWrapMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(Wrap));
            return mode;
        }
    }
}
