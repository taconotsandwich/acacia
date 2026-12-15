#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Dynamic obstacle that carves into the runtime navmesh. Carving is debounced
/// by <see cref="CarveMoveThreshold"/> to avoid per-frame re-triangulation.
/// </summary>
public sealed partial class NavMeshObstacle3D : Component3D
{
    private ObstacleShape3D _shape = ObstacleShape3D.Default;
    private float _carveMoveThreshold = 0.1f;

    internal NavMeshObstacle3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The obstacle shape used for carving and RVO avoidance.</summary>
    public ObstacleShape3D Shape
    {
        get => _shape;
        set
        {
            value.Validate(nameof(value));
            _shape = value;
        }
    }

    /// <summary>Whether carving is enabled. When false, the obstacle only participates in RVO.</summary>
    public bool Carve { get; set; } = true;

    /// <summary>
    /// Threshold: obstacle must move more than this distance before re-carving.
    /// </summary>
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
