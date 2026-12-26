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
    private NavAgentTypeId[] _agentTypeIds = Array.Empty<NavAgentTypeId>();
    private NavAreaId? _areaOverride;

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
        get => _agentTypeIds.ToArray();
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            _agentTypeIds = value.ToArray();
        }
    }

    /// <summary>
    /// Area override. <c>null</c> uses the default (Walkable); otherwise a
    /// defined area in the navmesh area table.
    /// </summary>
    public NavAreaId? AreaOverride
    {
        get => _areaOverride;
        set
        {
            if (value.HasValue)
                NavigationGuards.RequireArea(value.Value, nameof(value));
            _areaOverride = value;
        }
    }

    /// <summary>Whether to include child nodes' geometry.</summary>
    public bool CollectChildren { get; set; } = true;
}
