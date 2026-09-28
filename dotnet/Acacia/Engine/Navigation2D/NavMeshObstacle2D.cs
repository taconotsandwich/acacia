#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Shape options for a <see cref="NavMeshObstacle2D"/>.</summary>
public enum ObstacleShape2D
{
    Box = 0,
    Circle = 1,
}

/// <summary>Dynamic 2D obstacle that carves into the runtime navmesh.</summary>
public sealed partial class NavMeshObstacle2D : Component2D
{
    private ObstacleShape2D _shape = ObstacleShape2D.Box;
    private Vector2 _size = Vector2.One;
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
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _shape = value;
        }
    }

    public Vector2 Size
    {
        get => _size;
        set
        {
            RuntimeReferenceGuards.RequireFinite(value, nameof(value));
            NavigationGuards.RequirePositive(value.X, nameof(value));
            NavigationGuards.RequirePositive(value.Y, nameof(value));
            _size = value;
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
