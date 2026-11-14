using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering2D;

/// <summary>Renders a 2D sprite in the world.</summary>
public sealed class SpriteRenderer : Renderer2D
{
    internal SpriteRenderer(EntityRef entity) : base(entity) { }

    /// <summary>Add a sprite renderer with white tint, visible, and sorting order zero.</summary>
    public static unsafe SpriteRenderer Add(EntityRef entity, AssetRef<Sprite> sprite)
    {
        RuntimeReferenceGuards.RequireAssetId(sprite.Id, nameof(sprite));
        EntityGuards.EnsureAlive(entity.Inner);
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(sprite.Id.Value, new Span<byte>(idBytes, 16));
        ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_add(entity.Inner, (nint)idBytes));
        return (SpriteRenderer)NativeComponentCache.GetOrCreate(
            entity.Inner, ManagedComponentKind.SpriteRenderer, () => new SpriteRenderer(entity))!;
    }

    /// <summary>Remove the renderer while preserving the entity and its other components.</summary>
    public static void Remove(EntityRef entity)
    {
        EntityGuards.EnsureAlive(entity.Inner);
        ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_remove(entity.Inner));
        NativeComponentCache.Remove(entity.Inner, ManagedComponentKind.SpriteRenderer);
    }

    /// <summary>Return the entity's native SpriteRenderer wrapper, throwing if absent.</summary>
    public static SpriteRenderer Of(EntityRef entity) =>
        ComponentRegistry.TryGet<SpriteRenderer>(entity.Inner, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a SpriteRenderer component.");


    /// <summary>sRGB tint and alpha multiplier. White preserves the sprite's original appearance.</summary>
    public unsafe Color Color
    {
        get
        {
            FfiColor color;
            ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_get_color(Entity.Inner, (nint)(&color)));
            return new Color(color.R, color.G, color.B, color.A);
        }
        set
        {
            FfiColor color = new() { R = value.R, G = value.G, B = value.B, A = value.A };
            ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_color(Entity.Inner, (nint)(&color)));
        }
    }

    /// <summary>sRGB fill colour; alpha is the fill amount. <see cref="Color.Clear"/> leaves the sprite unchanged.</summary>
    /// <remarks>
    /// The fill replaces the sprite's colour by the fill amount and keeps its
    /// alpha mask, so a full fill paints the sprite's silhouette solid. The
    /// tint's RGB does not apply to the fill; the tint's alpha still fades it.
    /// </remarks>
    public unsafe Color Fill
    {
        get
        {
            FfiColor fill;
            ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_get_fill(Entity.Inner, (nint)(&fill)));
            return new Color(fill.R, fill.G, fill.B, fill.A);
        }
        set
        {
            FfiColor fill = new() { R = value.R, G = value.G, B = value.B, A = value.A };
            ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_fill(Entity.Inner, (nint)(&fill)));
        }
    }

    /// <summary>Horizontal flip.</summary>
    public bool FlipX
    {
        get => ReadBool(NativeMethods.acacia_render2d_sprite_renderer_get_flip_x(Entity.Inner), nameof(FlipX));
        set => ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_flip_x(
            Entity.Inner,
            (byte)(value ? 1 : 0)));
    }

    /// <summary>Vertical flip.</summary>
    public bool FlipY
    {
        get => ReadBool(NativeMethods.acacia_render2d_sprite_renderer_get_flip_y(Entity.Inner), nameof(FlipY));
        set => ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_flip_y(
            Entity.Inner,
            (byte)(value ? 1 : 0)));
    }

    /// <summary>Whether this sprite participates in 2D sprite rendering.</summary>
    /// <remarks>
    /// This does not disable the entity, scripts, child nodes, physics, or
    /// animation state; it only suppresses this renderer's sprite emission.
    /// </remarks>
    public bool Visible
    {
        get => ReadBool(NativeMethods.acacia_render2d_sprite_renderer_get_visible(Entity.Inner), nameof(Visible));
        set => ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_visible(
            Entity.Inner,
            (byte)(value ? 1 : 0)));
    }

    /// <summary>Sorting order within the same layer.</summary>
    public int SortingOrder
    {
        get
        {
            int value = NativeMethods.acacia_render2d_sprite_renderer_get_sorting_order(Entity.Inner);
            if (value == int.MinValue)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Native SpriteRenderer sorting order read failed", StatusCode.InternalError));
            return value;
        }
        set
        {
            if (value < short.MinValue || value > short.MaxValue)
                throw new ArgumentOutOfRangeException(nameof(value), value, "SortingOrder must fit in a signed 16-bit integer.");
            ThrowIfFailed(NativeMethods.acacia_render2d_sprite_renderer_set_sorting_order(
                Entity.Inner,
                value));
        }
    }

    /// <summary>The displayed <see cref="Sprite"/> asset.</summary>
    /// <remarks>
    /// Setting this writes through to the underlying ECS component via FFI.
    /// The new handle is resolved through the world's AssetServer so it
    /// participates in the catalog reference graph -- callers should not
    /// pre-load the sprite to keep it alive, the renderer will hold the
    /// reference once set.
    /// </remarks>
    public unsafe AssetRef<Sprite> Sprite
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            StatusCode status = NativeMethods.acacia_render2d_sprite_renderer_get_sprite(
                Entity.Inner, (IntPtr)idBytes);
            ThrowIfFailed(status);
            return AssetRef<Sprite>.From(AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16))));
        }
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
            StatusCode status = NativeMethods.acacia_render2d_sprite_renderer_set_sprite(
                Entity.Inner, (IntPtr)idBytes);
            ThrowIfFailed(status);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native SpriteRenderer call failed", status));
    }

    private static bool ReadBool(byte value, string propertyName) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(
            NativeErrors.Describe($"Native SpriteRenderer {propertyName} read failed", StatusCode.InternalError)),
    };
}
