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
    private int[] _agentTypeIds = Array.Empty<int>();
    private int _areaOverride = -1;

    internal NavMeshSurface3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>
    /// Which agent types this surface contributes to. Empty = all agent types.
    /// </summary>
    public int[] AgentTypeIds
    {
        get => _agentTypeIds.ToArray();
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            foreach (var id in value)
                NavigationGuards.RequireAgentTypeId(id, nameof(value));
            _agentTypeIds = value.ToArray();
        }
    }

    /// <summary>
    /// Area override. -1 = use the default (Walkable). Otherwise the index of
    /// a defined area in the navmesh area table.
    /// </summary>
    public int AreaOverride
    {
        get => _areaOverride;
        set
        {
            if (value != -1)
                NavigationGuards.RequireAreaIndex(value, nameof(value));
            _areaOverride = value;
        }
    }

    /// <summary>Whether to include child nodes' geometry.</summary>
    public bool CollectChildren { get; set; } = true;
}
