#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Marks a node's geometry as input for navmesh baking. Surface geometry is
/// collected at bake time and rasterized into the heightfield. Runtime
/// modification is intentionally limited because navmesh data is precomputed.
/// </summary>
/// <remarks>
/// Node mesh geometry is collected from <c>MeshFilter</c> when the 3D render
/// domain (<c>acacia-rendering3d</c>) is present, alongside <c>Tilemap3D</c>
/// navigation sources. A dedicated server build without the 3D render domain
/// has no <c>MeshFilter</c> and therefore collects no geometry from node
/// meshes. Transform motion on a navigation source triggers automatic rebaking
/// only after the transform has rested for 30 fixed ticks; objects that never
/// rest stay in the navmesh where the last bake saw them and belong outside
/// the surface or should use a <see cref="NavMeshObstacle3D"/>.
/// </remarks>
public sealed partial class NavMeshSurface3D : Component3D
{
    internal NavMeshSurface3D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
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
                    NativeMethods.acacia_nav_surface3d_get_agent_types(Entity, buffer, capacity, required),
                "NavMeshSurface3D agent types read failed",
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
                        NativeMethods.acacia_nav_surface3d_set_agent_types(Entity, (nint)ptr, (uint)ids.Length),
                        "NavMeshSurface3D agent types write failed"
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

    private unsafe FfiNavMeshSurface ReadData()
    {
        FfiNavMeshSurface data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_surface3d_get(Entity, (nint)(&data)),
            "NavMeshSurface3D read failed"
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshSurface data)
    {
        FfiNavMeshSurface copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_surface3d_set(Entity, (nint)(&copy)),
            "NavMeshSurface3D write failed"
        );
    }
}
