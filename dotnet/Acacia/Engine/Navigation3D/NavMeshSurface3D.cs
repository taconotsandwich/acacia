#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Marks a node's geometry as input for navmesh baking. Surface geometry is
/// collected at bake time and rasterized into the heightfield. Runtime
/// modification is intentionally limited because navmesh data is precomputed.
/// </summary>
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
