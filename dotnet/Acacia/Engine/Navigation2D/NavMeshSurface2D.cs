#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Marks 2D node geometry as input for navmesh baking.</summary>
public sealed partial class NavMeshSurface2D : Component2D
{
    private NavAgentTypeId[] _agentTypeIds = Array.Empty<NavAgentTypeId>();
    private NavAreaId? _areaOverride;
    private Vector2[] _outline = Array.Empty<Vector2>();

    internal NavMeshSurface2D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform2D = Transform2D.For(entity);
    }

    public NavAgentTypeId[] AgentTypeIds
    {
        get => _agentTypeIds.ToArray();
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            _agentTypeIds = value.ToArray();
        }
    }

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

    public bool CollectChildren { get; set; } = true;

    public Vector2[] Outline
    {
        get => _outline.ToArray();
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            foreach (Vector2 point in value)
                NavigationGuards.RequireFinite(point, nameof(value));
            _outline = value.ToArray();
        }
    }
}
