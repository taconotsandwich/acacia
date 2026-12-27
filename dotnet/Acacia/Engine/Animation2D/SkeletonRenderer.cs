#nullable enable
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Renders a 2D skeletal <see cref="Animator2D"/> entity with two-color tinting,
/// solid fill flashes, texture overrides, per-slot tints, and separator slots.
/// </summary>
public sealed partial class SkeletonRenderer : Renderer2D
{
    private const int InitialSeparatorCapacity = 16;

    internal SkeletonRenderer(Entity entity)
        : base(entity) { }

    /// <summary>Return the entity's native SkeletonRenderer wrapper, throwing if absent.</summary>
    public static SkeletonRenderer Of(Entity entity) =>
        ComponentRegistry.TryGet<SkeletonRenderer>(entity, out var renderer)
            ? renderer!
            : throw new InvalidOperationException("Entity does not have a SkeletonRenderer component.");

    /// <summary>Light tint and alpha multiplier in unit RGBA range.</summary>
    public unsafe Color Color
    {
        get
        {
            Color color;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_color(Entity, (IntPtr)(&color)),
                "SkeletonRenderer color read failed"
            );
            return color;
        }
        set
        {
            Color color = value;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_color(Entity, (IntPtr)(&color)),
                "SkeletonRenderer color write failed"
            );
        }
    }

    /// <summary>Optional two-color dark tint in unit RGBA range.</summary>
    public unsafe Color? DarkColor
    {
        get
        {
            byte hasDark = 0;
            Color color;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_dark_color(Entity, (IntPtr)(&hasDark), (IntPtr)(&color)),
                "SkeletonRenderer dark color read failed"
            );
            return Animation2DInterop.ReadBoolByte(hasDark, nameof(DarkColor)) ? color : null;
        }
        set
        {
            byte hasDark = value.HasValue ? (byte)1 : (byte)0;
            Color color = value ?? Color.Black;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_dark_color(Entity, hasDark, (IntPtr)(&color)),
                "SkeletonRenderer dark color write failed"
            );
        }
    }

    /// <summary>Solid fill color (alpha is fill strength); <see cref="Color.Clear"/> disables fill.</summary>
    public unsafe Color Fill
    {
        get
        {
            Color fill;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_fill(Entity, (IntPtr)(&fill)),
                "SkeletonRenderer fill read failed"
            );
            return fill;
        }
        set
        {
            Color fill = value;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_fill(Entity, (IntPtr)(&fill)),
                "SkeletonRenderer fill write failed"
            );
        }
    }

    /// <summary>The sort layer this skeleton draws in.</summary>
    public unsafe SortLayer SortLayer
    {
        get
        {
            byte index = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_sort_layer(Entity, (IntPtr)(&index)),
                "SkeletonRenderer sort layer read failed"
            );
            return new SortLayer(index);
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_sort_layer(Entity, value.Index),
                "SkeletonRenderer sort layer write failed"
            );
    }

    /// <summary>Base draw order within <see cref="SortLayer"/>.</summary>
    public unsafe SortOrder SortOrder
    {
        get
        {
            short order = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_sort_order(Entity, (IntPtr)(&order)),
                "SkeletonRenderer sort order read failed"
            );
            return new SortOrder(order);
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_sort_order(Entity, value.Value),
                "SkeletonRenderer sort order write failed"
            );
    }

    /// <summary>Whether this skeleton participates in 2D rendering.</summary>
    public unsafe bool Visible
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_visible(Entity, (IntPtr)(&raw)),
                "SkeletonRenderer visible read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(Visible));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_visible(Entity, value ? (byte)1 : (byte)0),
                "SkeletonRenderer visible write failed"
            );
    }

    /// <summary>Whether texel RGB values are premultiplied by alpha.</summary>
    public unsafe bool PremultipliedAlpha
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_premultiplied_alpha(Entity, (IntPtr)(&raw)),
                "SkeletonRenderer premultiplied alpha read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(PremultipliedAlpha));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_premultiplied_alpha(Entity, value ? (byte)1 : (byte)0),
                "SkeletonRenderer premultiplied alpha write failed"
            );
    }

    /// <summary>Optional texture override sampled across all slots.</summary>
    public unsafe TextureRef TextureOverride
    {
        get
        {
            FfiTextureRef ffi;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_get_texture_override(Entity, (IntPtr)(&ffi)),
                "SkeletonRenderer texture override read failed"
            );
            return TextureRef.FromFfi(ffi);
        }
        set
        {
            FfiTextureRef ffi = value.ToFfi();
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton_renderer_set_texture_override(Entity, (IntPtr)(&ffi)),
                "SkeletonRenderer texture override write failed"
            );
        }
    }

    /// <summary>Read the per-slot tint override for <paramref name="slot"/>, or null if none is set.</summary>
    public unsafe SlotTintOverride2D? SlotTintOverride(ushort slot)
    {
        byte has = 0;
        Color color;
        byte hasDark = 0;
        Color dark;
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_skeleton_renderer_get_slot_tint_override(
                Entity,
                slot,
                (IntPtr)(&has),
                (IntPtr)(&color),
                (IntPtr)(&hasDark),
                (IntPtr)(&dark)
            ),
            "SkeletonRenderer slot tint override read failed"
        );
        if (!Animation2DInterop.ReadBoolByte(has, nameof(SlotTintOverride)))
            return null;
        Color? darkColor = Animation2DInterop.ReadBoolByte(hasDark, nameof(SlotTintOverride2D.DarkColor)) ? dark : null;
        return new SlotTintOverride2D(color, darkColor);
    }

    /// <summary>Set a per-slot tint override for <paramref name="slot"/>.</summary>
    public unsafe void SetSlotTintOverride(ushort slot, SlotTintOverride2D tint)
    {
        Color color = tint.Color;
        byte hasDark = tint.DarkColor.HasValue ? (byte)1 : (byte)0;
        Color dark = tint.DarkColor ?? Color.Black;
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_skeleton_renderer_set_slot_tint_override(
                Entity,
                slot,
                (IntPtr)(&color),
                hasDark,
                (IntPtr)(&dark)
            ),
            "SkeletonRenderer slot tint override write failed"
        );
    }

    /// <summary>Clear the per-slot tint override for <paramref name="slot"/>, returning true if present.</summary>
    public unsafe bool ClearSlotTintOverride(ushort slot)
    {
        byte removed = 0;
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_skeleton_renderer_clear_slot_tint_override(Entity, slot, (IntPtr)(&removed)),
            "SkeletonRenderer clear slot tint override failed"
        );
        return Animation2DInterop.ReadBoolByte(removed, nameof(ClearSlotTintOverride));
    }

    /// <summary>Clear all per-slot tint overrides.</summary>
    public void ClearSlotTintOverrides() =>
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_skeleton_renderer_clear_slot_tint_overrides(Entity),
            "SkeletonRenderer clear slot tint overrides failed"
        );

    /// <summary>Sorted slot indices that split the skeleton's draw stream across sort orders.</summary>
    public unsafe IReadOnlyList<ushort> SeparatorSlots
    {
        get
        {
            ushort* stackBuf = stackalloc ushort[InitialSeparatorCapacity];
            uint required = 0;
            StatusCode status = NativeMethods.acacia_skeleton_renderer_get_separator_slots(
                Entity,
                (IntPtr)stackBuf,
                InitialSeparatorCapacity,
                (IntPtr)(&required)
            );
            if (status == StatusCode.Ok)
            {
                if (required == 0)
                    return Array.Empty<ushort>();
                ushort[] result = new ushort[required];
                for (int i = 0; i < result.Length; i++)
                    result[i] = stackBuf[i];
                return result;
            }
            if (status == StatusCode.InvalidArgument && required > InitialSeparatorCapacity)
            {
                ushort[] heap = new ushort[required];
                fixed (ushort* ptr = heap)
                {
                    uint second = 0;
                    Animation2DInterop.ThrowIfFailed(
                        NativeMethods.acacia_skeleton_renderer_get_separator_slots(
                            Entity,
                            (IntPtr)ptr,
                            heap.Length,
                            (IntPtr)(&second)
                        ),
                        "SkeletonRenderer separator slots read failed"
                    );
                }
                return heap;
            }
            Animation2DInterop.ThrowIfFailed(status, "SkeletonRenderer separator slots read failed");
            return Array.Empty<ushort>();
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            if (value.Count == 0)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_skeleton_renderer_set_separator_slots(Entity, IntPtr.Zero, 0),
                    "SkeletonRenderer separator slots write failed"
                );
                return;
            }
            ushort[] array = new ushort[value.Count];
            for (int i = 0; i < array.Length; i++)
                array[i] = value[i];
            fixed (ushort* ptr = array)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_skeleton_renderer_set_separator_slots(Entity, (IntPtr)ptr, array.Length),
                    "SkeletonRenderer separator slots write failed"
                );
            }
        }
    }
}
