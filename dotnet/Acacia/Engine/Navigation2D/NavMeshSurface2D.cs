#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Marks 2D node geometry as input for navmesh baking.</summary>
public sealed partial class NavMeshSurface2D : Component2D
{
    private int[] _agentTypeIds = Array.Empty<int>();
    private int _areaOverride = -1;
    private Vector2[] _outline = Array.Empty<Vector2>();

    internal NavMeshSurface2D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform2D = Transform2D.For(entity.Inner);
    }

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
