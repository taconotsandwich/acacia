#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Dynamic obstacle that carves into the runtime navmesh. Carving is debounced
/// by <see cref="CarveMoveThreshold"/> to avoid per-frame re-triangulation.
/// </summary>
/// <remarks>Every member throws <see cref="NavObstacleException"/> when the node is gone or has no obstacle.</remarks>
public sealed partial class NavMeshObstacle3D : Component3D
{
    internal NavMeshObstacle3D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform3D = Transform3D.For(entity);
    }

    /// <summary>The obstacle shape used for carving and RVO avoidance.</summary>
    public ObstacleShape3D Shape
    {
        get
        {
            FfiNavMeshObstacle3D data = ReadData();
            return (ObstacleShape3DKind)data.ShapeKind == ObstacleShape3DKind.Cylinder
                ? ObstacleShape3D.Cylinder(data.Radius, data.Height)
                : ObstacleShape3D.Box(NavigationGuards.ToVector3(data.HalfExtents));
        }
        set
        {
            FfiNavMeshObstacle3D data = ReadData();
            bool box = value.Kind == ObstacleShape3DKind.Box;
            data.ShapeKind = (byte)value.Kind;
            data.HalfExtents = NavigationGuards.ToVec3(box ? value.HalfExtents : Vector3.Zero);
            data.Radius = box ? 0f : value.Radius;
            data.Height = box ? 0f : value.Height;
            WriteData(in data);
        }
    }

    /// <summary>Whether carving is enabled. When false, the obstacle only participates in RVO.</summary>
    public bool Carve
    {
        get => ReadData().Carve != 0;
        set
        {
            FfiNavMeshObstacle3D data = ReadData();
            data.Carve = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>
    /// Threshold: obstacle must move more than this distance before re-carving.
    /// </summary>
    [Range(0f, 5f)]
    public float CarveMoveThreshold
    {
        get => ReadData().CarveMoveThreshold;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            FfiNavMeshObstacle3D data = ReadData();
            data.CarveMoveThreshold = value;
            WriteData(in data);
        }
    }

    private unsafe FfiNavMeshObstacle3D ReadData()
    {
        FfiNavMeshObstacle3D data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_obstacle3d_get(Entity, (nint)(&data)),
            "NavMeshObstacle3D read failed",
            NavObstacleException.From
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshObstacle3D data)
    {
        FfiNavMeshObstacle3D copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_obstacle3d_set(Entity, (nint)(&copy)),
            "NavMeshObstacle3D write failed",
            NavObstacleException.From
        );
    }
}
