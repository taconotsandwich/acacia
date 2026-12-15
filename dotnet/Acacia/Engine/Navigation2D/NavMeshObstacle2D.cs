#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Dynamic 2D obstacle that carves into the runtime navmesh.</summary>
public sealed partial class NavMeshObstacle2D : Component2D
{
    private ObstacleShape2D _shape = ObstacleShape2D.Default;
    private float _carveMoveThreshold = 0.1f;

    internal NavMeshObstacle2D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform2D = Transform2D.For(entity.Inner);
    }

    public ObstacleShape2D Shape
    {
        get => _shape;
        set
        {
            value.Validate(nameof(value));
            _shape = value;
        }
    }

    public bool Carve { get; set; } = true;

    [Range(0f, 5f)]
    public float CarveMoveThreshold
    {
        get => _carveMoveThreshold;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _carveMoveThreshold = value;
        }
    }
}
