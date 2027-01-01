#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Marks 2D node geometry as input for navmesh baking.</summary>
public sealed partial class NavMeshSurface2D : Component2D
{
    internal NavMeshSurface2D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform2D = Transform2D.For(entity);
    }

    /// <summary>
    /// Which agent types this surface contributes to. Empty = all agent types.
    /// </summary>
    public NavAgentTypeId[] AgentTypeIds
    {
        get
        {
            uint[] ids = NavigationGuards.ReadList<uint>(
                (buffer, capacity, required) =>
                    NativeMethods.acacia_nav_surface2d_get_agent_types(Entity, buffer, capacity, required),
                "NavMeshSurface2D agent types read failed",
                NavigationGuards.Plain
            );
            return Array.ConvertAll(ids, static id => new NavAgentTypeId(id));
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            uint[] ids = Array.ConvertAll(value, static id => id.Value);
            unsafe
            {
                fixed (uint* ptr = ids)
                    NavigationGuards.ThrowIfFailed(
                        NativeMethods.acacia_nav_surface2d_set_agent_types(Entity, (nint)ptr, (uint)ids.Length),
                        "NavMeshSurface2D agent types write failed"
                    );
            }
        }
    }

    /// <summary>
    /// Area override. <c>null</c> uses the default (Walkable); otherwise a
    /// defined area in the navmesh area table.
    /// </summary>
    public NavAreaId? AreaOverride
    {
        get
        {
            FfiNavMeshSurface data = ReadData();
            return data.HasAreaOverride != 0 ? new NavAreaId(data.AreaOverride) : null;
        }
        set
        {
            FfiNavMeshSurface data = ReadData();
            data.HasAreaOverride = value.HasValue ? (byte)1 : (byte)0;
            data.AreaOverride = value.GetValueOrDefault().Value;
            WriteData(in data);
        }
    }

    /// <summary>Whether to include child nodes' geometry.</summary>
    public bool CollectChildren
    {
        get => ReadData().CollectChildren != 0;
        set
        {
            FfiNavMeshSurface data = ReadData();
            data.CollectChildren = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>The outline of the walkable area, in the node's local space.</summary>
    public Vector2[] Outline
    {
        get
        {
            Vec2[] points = NavigationGuards.ReadList<Vec2>(
                (buffer, capacity, required) =>
                    NativeMethods.acacia_nav_surface2d_get_outline(Entity, buffer, capacity, required),
                "NavMeshSurface2D outline read failed",
                NavigationGuards.Plain
            );
            return Array.ConvertAll(points, NavigationGuards.ToVector2);
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            foreach (Vector2 point in value)
                NavigationGuards.RequireFinite(point, nameof(value));
            Vec2[] points = Array.ConvertAll(value, NavigationGuards.ToVec2);
            unsafe
            {
                fixed (Vec2* ptr = points)
                    NavigationGuards.ThrowIfFailed(
                        NativeMethods.acacia_nav_surface2d_set_outline(Entity, (nint)ptr, (uint)points.Length),
                        "NavMeshSurface2D outline write failed"
                    );
            }
        }
    }

    private unsafe FfiNavMeshSurface ReadData()
    {
        FfiNavMeshSurface data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_surface2d_get(Entity, (nint)(&data)),
            "NavMeshSurface2D read failed"
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshSurface data)
    {
        FfiNavMeshSurface copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_surface2d_set(Entity, (nint)(&copy)),
            "NavMeshSurface2D write failed"
        );
    }
}
