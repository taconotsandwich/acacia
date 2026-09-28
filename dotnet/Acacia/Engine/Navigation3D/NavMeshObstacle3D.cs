#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Shape options for a <see cref="NavMeshObstacle3D"/>.
/// </summary>
public enum ObstacleShape3D
{
    /// <summary>An axis-aligned box obstacle.</summary>
    Box = 0,
    /// <summary>A cylinder obstacle (radius derived from Size.X, height from Size.Y).</summary>
    Cylinder = 1,
}

/// <summary>
/// Dynamic obstacle that carves into the runtime navmesh. Carving is debounced
/// by <see cref="CarveMoveThreshold"/> to avoid per-frame re-triangulation.
/// </summary>
public sealed partial class NavMeshObstacle3D : Component3D
{
    private ObstacleShape3D _shape = ObstacleShape3D.Box;
    private Vector3 _size = Vector3.One;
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
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            _shape = value;
        }
    }

    /// <summary>
    /// World-space size of the obstacle. For <see cref="ObstacleShape3D.Box"/>
    /// this is full size on each axis. For <see cref="ObstacleShape3D.Cylinder"/>
    /// the X component is the diameter and the Y component is the height.
    /// </summary>
    public Vector3 Size
    {
        get => _size;
        set
        {
            NavigationGuards.RequireFinite(value, nameof(value));
            NavigationGuards.RequirePositive(value.X, nameof(value));
            NavigationGuards.RequirePositive(value.Y, nameof(value));
            NavigationGuards.RequirePositive(value.Z, nameof(value));
            _size = value;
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
