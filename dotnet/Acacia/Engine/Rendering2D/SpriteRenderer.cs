using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

/// <summary>Renders a 2D sprite in the world.</summary>
public sealed class SpriteRenderer : Renderer2D
{
    private const byte FilterOfAtlas = byte.MaxValue;

    private const byte NoError = byte.MaxValue;

    internal SpriteRenderer(Entity entity)
        : base(entity) { }

    /// <summary>Return the entity's native SpriteRenderer wrapper, throwing if absent.</summary>
    public static SpriteRenderer Of(Entity entity) =>
        ComponentRegistry.TryGet<SpriteRenderer>(entity, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a SpriteRenderer component.");

    /// <summary>sRGB tint and alpha multiplier. White preserves the sprite's original appearance.</summary>
    public unsafe Color Color
    {
        get
        {
            Color color;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_color(Entity, (nint)(&color)));
            return color;
        }
        set
        {
            Color color = value;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_color(Entity, (nint)(&color)));
        }
    }

    /// <summary>
    /// sRGB fill colour; alpha is the fill amount. <see cref="Color.Clear"/> leaves the sprite unchanged.
    /// </summary>
    /// <remarks>
    /// The fill replaces the sprite's colour by the fill amount and keeps its
    /// alpha mask, so a full fill paints the sprite's silhouette solid. The
    /// tint's RGB does not apply to the fill; the tint's alpha still fades it.
    /// </remarks>
    public unsafe Color Fill
    {
        get
        {
            Color fill;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_fill(Entity, (nint)(&fill)));
            return fill;
        }
        set
        {
            Color fill = value;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_fill(Entity, (nint)(&fill)));
        }
    }

    /// <summary>Horizontal flip.</summary>
    public bool FlipX
    {
        get => ReadBool(NativeMethods.acacia_sprite_renderer_get_flip_x(Entity), nameof(FlipX));
        set => ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_flip_x(Entity, (byte)(value ? 1 : 0)));
    }

    /// <summary>Vertical flip.</summary>
    public bool FlipY
    {
        get => ReadBool(NativeMethods.acacia_sprite_renderer_get_flip_y(Entity), nameof(FlipY));
        set => ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_flip_y(Entity, (byte)(value ? 1 : 0)));
    }

    /// <summary>Whether this sprite participates in 2D sprite rendering.</summary>
    /// <remarks>
    /// This does not disable the entity, scripts, child nodes, physics, or
    /// animation state; it only suppresses this renderer's sprite emission.
    /// </remarks>
    public bool Visible
    {
        get => ReadBool(NativeMethods.acacia_sprite_renderer_get_visible(Entity), nameof(Visible));
        set => ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_visible(Entity, (byte)(value ? 1 : 0)));
    }

    /// <summary>How this sprite picks its pivot: the sprite asset's baked pivot or a runtime override.</summary>
    public unsafe PivotMode PivotMode
    {
        get
        {
            byte isOverride;
            Vec2 pivot;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_renderer_get_pivot_mode(Entity, (nint)(&isOverride), (nint)(&pivot))
            );
            return isOverride switch
            {
                0 => new PivotMode.Asset(),
                1 => new PivotMode.Override(new Vector2(pivot.X, pivot.Y)),
                _ => throw new InvalidOperationException(
                    NativeErrors.Describe("Native SpriteRenderer PivotMode read failed", StatusCode.InternalError)
                ),
            };
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            switch (value)
            {
                case PivotMode.Asset:
                    ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_pivot_mode(Entity, 0, nint.Zero));
                    break;
                case PivotMode.Override(var pivot):
                    RuntimeReferenceGuards.RequireFinite(pivot, nameof(value));
                    Vec2 nativePivot = new() { X = pivot.X, Y = pivot.Y };
                    ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_pivot_mode(Entity, 1, (nint)(&nativePivot)));
                    break;
                default:
                    throw new ArgumentOutOfRangeException(nameof(value), value, "Unsupported PivotMode variant.");
            }
        }
    }

    /// <summary>The sort layer the sprite draws in: a lower layer draws first.</summary>
    public unsafe SortLayer SortLayer
    {
        get
        {
            byte index;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_sort_layer(Entity, (nint)(&index)));
            return new SortLayer(index);
        }
        set => ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_sort_layer(Entity, value.Index));
    }

    /// <summary>Where the sprite draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public unsafe SortOrder SortOrder
    {
        get
        {
            short order;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_sort_order(Entity, (nint)(&order)));
            return new SortOrder(order);
        }
        set => ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_sort_order(Entity, value.Value));
    }

    /// <summary>How this sprite maps its texture across world space.</summary>
    public unsafe SpriteDrawMode DrawMode
    {
        get
        {
            byte raw;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_draw_mode(Entity, (nint)(&raw)));
            var mode = (SpriteDrawMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(DrawMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_draw_mode(Entity, (byte)value));
        }
    }

    /// <summary>
    /// Target world-unit dimensions used in <see cref="SpriteDrawMode.Sliced"/> and
    /// <see cref="SpriteDrawMode.Tiled"/> modes.
    /// </summary>
    public unsafe Vector2 Size
    {
        get
        {
            Vector2 size;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_size(Entity, (nint)(&size)));
            return size;
        }
        set
        {
            Vector2 size = value;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_size(Entity, (nint)(&size)));
        }
    }

    /// <summary>
    /// The sampler filter the sprite is forced to, or null for the one of its texture atlas.
    /// </summary>
    public unsafe FilterMode? FilterMode
    {
        get
        {
            byte raw;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_filter_mode(Entity, (nint)(&raw)));
            if (raw == FilterOfAtlas)
                return null;
            var mode = (FilterMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(FilterMode));
            return mode;
        }
        set
        {
            if (value is { } mode)
                EnumGuards.ThrowIfUndefined(mode, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_sprite_renderer_set_filter_mode(
                    Entity,
                    value is { } set ? (byte)set : FilterOfAtlas
                )
            );
        }
    }

    /// <summary>How this sprite interacts with active <see cref="SpriteMask"/> stencil regions.</summary>
    public unsafe SpriteMaskInteraction MaskInteraction
    {
        get
        {
            byte raw;
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_get_mask_interaction(Entity, (nint)(&raw)));
            var interaction = (SpriteMaskInteraction)raw;
            EnumGuards.ThrowIfUndefined(interaction, nameof(MaskInteraction));
            return interaction;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_sprite_renderer_set_mask_interaction(Entity, (byte)value));
        }
    }

    /// <summary>
    /// Optional custom <see cref="MaterialInstanceAsset"/> drawn in place of the
    /// built-in sprite shader, or <see cref="AssetRef{MaterialInstanceAsset}.Empty"/>
    /// to use the built-in sprite pipeline.
    /// </summary>
    public unsafe AssetRef<MaterialInstanceAsset> Material
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            StatusCode status = NativeMethods.acacia_sprite_renderer_get_material(Entity, (IntPtr)idBytes);
            ThrowIfFailed(status);
            Guid guid = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16));
            return guid == Guid.Empty
                ? AssetRef<MaterialInstanceAsset>.Empty
                : AssetRef<MaterialInstanceAsset>.From(AssetId.FromUuid(guid));
        }
        set
        {
            byte* idBytes = stackalloc byte[16];
            Guid guid = value.IsEmpty ? Guid.Empty : value.Id.Value;
            UuidConvert.ToBigEndian(guid, new Span<byte>(idBytes, 16));
            StatusCode status = NativeMethods.acacia_sprite_renderer_set_material(Entity, (IntPtr)idBytes);
            ThrowIfFailed(status);
        }
    }

    /// <summary>The displayed <see cref="SpriteAsset"/> asset.</summary>
    /// <remarks>
    /// Setting this writes through to the underlying ECS component via FFI.
    /// The new handle is resolved through the world's AssetServer so it
    /// participates in the catalog reference graph -- callers should not
    /// pre-load the sprite to keep it alive, the renderer will hold the
    /// reference once set.
    /// </remarks>
    public unsafe AssetRef<SpriteAsset> Sprite
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            StatusCode status = NativeMethods.acacia_sprite_renderer_get_sprite(Entity, (IntPtr)idBytes);
            ThrowIfFailed(status);
            return AssetRef<SpriteAsset>.From(
                AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)))
            );
        }
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
            StatusCode status = NativeMethods.acacia_sprite_renderer_set_sprite(Entity, (IntPtr)idBytes);
            ThrowIfFailed(status);
        }
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status == StatusCode.Ok)
            return;

        byte errorOrdinal = NativeMethods.acacia_sprite_renderer_last_error();
        if (errorOrdinal != NoError && Enum.IsDefined((SpriteRendererError)errorOrdinal))
        {
            throw new SpriteRendererException(
                (SpriteRendererError)errorOrdinal,
                NativeErrors.Describe("Native SpriteRenderer call failed", status)
            );
        }

        throw new InvalidOperationException(NativeErrors.Describe("Native SpriteRenderer call failed", status));
    }

    private static bool ReadBool(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe($"Native SpriteRenderer {propertyName} read failed", StatusCode.InternalError)
            ),
        };
}
