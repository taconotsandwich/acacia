#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Dynamic 2D obstacle that carves into the runtime navmesh.</summary>
/// <remarks>Every member throws <see cref="NavObstacleException"/> when the node is gone or has no obstacle.</remarks>
public sealed partial class NavMeshObstacle2D : Component2D
{
    internal NavMeshObstacle2D(Entity entity)
    {
        Entity = entity;
        if (entity.Bits != 0)
            Transform2D = Transform2D.For(entity);
    }

    /// <summary>The obstacle shape used for carving and RVO avoidance.</summary>
    public ObstacleShape2D Shape
    {
        get
        {
            FfiNavMeshObstacle2D data = ReadData();
            return (ObstacleShape2DKind)data.ShapeKind == ObstacleShape2DKind.Circle
                ? ObstacleShape2D.Circle(data.Radius)
                : ObstacleShape2D.Box(NavigationGuards.ToVector2(data.HalfExtents));
        }
        set
        {
            FfiNavMeshObstacle2D data = ReadData();
            bool box = value.Kind == ObstacleShape2DKind.Box;
            data.ShapeKind = (byte)value.Kind;
            data.HalfExtents = NavigationGuards.ToVec2(box ? value.HalfExtents : Vector2.Zero);
            data.Radius = box ? 0f : value.Radius;
            WriteData(in data);
        }
    }

    /// <summary>Whether carving is enabled. When false, the obstacle only participates in RVO.</summary>
    public bool Carve
    {
        get => ReadData().Carve != 0;
        set
        {
            FfiNavMeshObstacle2D data = ReadData();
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
            FfiNavMeshObstacle2D data = ReadData();
            data.CarveMoveThreshold = value;
            WriteData(in data);
        }
    }

    private unsafe FfiNavMeshObstacle2D ReadData()
    {
        FfiNavMeshObstacle2D data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_obstacle2d_get(Entity, (nint)(&data)),
            "NavMeshObstacle2D read failed",
            NavObstacleException.From
        );
        return data;
    }

    private unsafe void WriteData(in FfiNavMeshObstacle2D data)
    {
        FfiNavMeshObstacle2D copy = data;
        NavigationGuards.ThrowIfFailed(
            NativeMethods.acacia_nav_obstacle2d_set(Entity, (nint)(&copy)),
            "NavMeshObstacle2D write failed",
            NavObstacleException.From
        );
    }
}
