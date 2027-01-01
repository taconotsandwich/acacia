#nullable enable

using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering2D;

/// <summary>
/// Groups descendant sprites, skeletons, tilemaps, and 2D terrains so they sort atomically
/// against the rest of the 2D scene at this group's sort layer, sort order, and sort depth while
/// ordering their own children recursively in painter order across atlases.
/// </summary>
public sealed partial class SortingGroup : Component2D
{
    internal SortingGroup(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>The sort layer this group draws in: a lower layer draws first.</summary>
    public unsafe SortLayer SortLayer
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            byte index;
            ThrowIfFailed(
                NativeMethods.acacia_sorting_group_get_sort_layer(Entity, (nint)(&index)),
                "failed to read SortingGroup sort layer"
            );
            return new SortLayer(index);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sorting_group_set_sort_layer(Entity, value.Index),
                "failed to write SortingGroup sort layer"
            );
        }
    }

    /// <summary>Where this group draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public unsafe SortOrder SortOrder
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            short order;
            ThrowIfFailed(
                NativeMethods.acacia_sorting_group_get_sort_order(Entity, (nint)(&order)),
                "failed to read SortingGroup sort order"
            );
            return new SortOrder(order);
        }
        set
        {
            EntityGuards.EnsureAlive(Entity);
            ThrowIfFailed(
                NativeMethods.acacia_sorting_group_set_sort_order(Entity, value.Value),
                "failed to write SortingGroup sort order"
            );
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;

        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
