#nullable enable
using System.Numerics;

namespace Acacia.Engine;

/// <summary>
/// Shape options for a <see cref="NavMeshObstacle3D"/>.
/// </summary>
public enum ObstacleShape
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
public sealed class NavMeshObstacle3D : Component3D
{
    internal NavMeshObstacle3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The obstacle shape used for carving and RVO avoidance.</summary>
    public ObstacleShape Shape { get; set; } = ObstacleShape.Box;

    /// <summary>
    /// World-space size of the obstacle. For <see cref="ObstacleShape.Box"/>
    /// this is full size on each axis. For <see cref="ObstacleShape.Cylinder"/>
    /// the X component is the diameter and the Y component is the height.
    /// </summary>
    public Vector3 Size { get; set; } = Vector3.One;

    /// <summary>Whether carving is enabled. When false, the obstacle only participates in RVO.</summary>
    public bool Carve { get; set; } = true;

    /// <summary>
    /// Threshold: obstacle must move more than this distance before re-carving.
    /// </summary>
    [Range(0f, 5f)]
    public float CarveMoveThreshold { get; set; } = 0.1f;
}
