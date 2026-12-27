#nullable enable

using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// 2D stencil mask writing its <see cref="SpriteAsset"/> silhouette into the hardware stencil
/// buffer to reveal or hide renderers using <see cref="SpriteMaskInteraction"/>. While an active
/// <see cref="SpriteMask"/> is visible in the view, world-space text and world-space UI render
/// on top after the sprite stencil pass rather than interleaved.
/// </summary>
public sealed partial class SpriteMask : Component2D
{
    private const byte NoError = byte.MaxValue;

    internal SpriteMask(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>The <see cref="SpriteAsset"/> silhouette written into the stencil buffer.</summary>
    public unsafe AssetRef<SpriteAsset> Sprite
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte* idBytes = stackalloc byte[16];
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_sprite(Entity, (nint)idBytes),
                "failed to read SpriteMask sprite"
            );
            Guid uuid = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16));
            return uuid == Guid.Empty
                ? AssetRef<SpriteAsset>.Empty
                : AssetRef<SpriteAsset>.From(AssetId.FromUuid(uuid));
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(value.IsEmpty ? Guid.Empty : value.Id.Value, new Span<byte>(idBytes, 16));
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_sprite(Entity, (nint)idBytes),
                "failed to write SpriteMask sprite"
            );
        }
    }

    /// <summary>Alpha cutoff threshold in <c>[0.0, 1.0]</c>; texels below this value are discarded.</summary>
    public unsafe float AlphaCutoff
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            float cutoff;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_alpha_cutoff(Entity, (nint)(&cutoff)),
                "failed to read SpriteMask alpha cutoff"
            );
            return cutoff;
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_alpha_cutoff(Entity, value),
                "failed to write SpriteMask alpha cutoff"
            );
        }
    }

    /// <summary>Whether this mask is scoped to the custom back/front sort range.</summary>
    public unsafe bool IsCustomRangeActive
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte raw;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_is_custom_range_active(Entity, (nint)(&raw)),
                "failed to read SpriteMask custom range flag"
            );
            return raw != 0;
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_is_custom_range_active(Entity, (byte)(value ? 1 : 0)),
                "failed to write SpriteMask custom range flag"
            );
        }
    }

    /// <summary>Inclusive front sort layer bound when <see cref="IsCustomRangeActive"/> is true.</summary>
    public unsafe SortLayer FrontSortLayer
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte index;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_front_sort_layer(Entity, (nint)(&index)),
                "failed to read SpriteMask front sort layer"
            );
            return new SortLayer(index);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_front_sort_layer(Entity, value.Index),
                "failed to write SpriteMask front sort layer"
            );
        }
    }

    /// <summary>Inclusive front sort order bound when <see cref="IsCustomRangeActive"/> is true.</summary>
    public unsafe SortOrder FrontSortOrder
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            short order;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_front_sort_order(Entity, (nint)(&order)),
                "failed to read SpriteMask front sort order"
            );
            return new SortOrder(order);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_front_sort_order(Entity, value.Value),
                "failed to write SpriteMask front sort order"
            );
        }
    }

    /// <summary>Inclusive back sort layer bound when <see cref="IsCustomRangeActive"/> is true.</summary>
    public unsafe SortLayer BackSortLayer
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte index;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_back_sort_layer(Entity, (nint)(&index)),
                "failed to read SpriteMask back sort layer"
            );
            return new SortLayer(index);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_back_sort_layer(Entity, value.Index),
                "failed to write SpriteMask back sort layer"
            );
        }
    }

    /// <summary>Inclusive back sort order bound when <see cref="IsCustomRangeActive"/> is true.</summary>
    public unsafe SortOrder BackSortOrder
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            short order;
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_get_back_sort_order(Entity, (nint)(&order)),
                "failed to read SpriteMask back sort order"
            );
            return new SortOrder(order);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sprite_mask_set_back_sort_order(Entity, value.Value),
                "failed to write SpriteMask back sort order"
            );
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;

        byte errorOrdinal = NativeMethods.acacia_sprite_mask_last_error();
        if (errorOrdinal != NoError && Enum.IsDefined((SpriteMaskError)errorOrdinal))
        {
            throw new SpriteMaskException((SpriteMaskError)errorOrdinal, NativeErrors.Describe(message, status));
        }

        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
