#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// Bake-time statistics for a loaded 2D navmesh, returned by
/// <see cref="NavigationWorld2D.NavMeshStats"/>.
/// </summary>
internal readonly struct NavMeshStats2D
{
    /// <summary>Approximate in-memory size of the navmesh in bytes.</summary>
    public readonly ulong EstimatedBytes;

    /// <summary>Polygon-mesh vertex count.</summary>
    public readonly uint VertexCount;

    /// <summary>Polygon-mesh polygon count.</summary>
    public readonly uint PolygonCount;

    /// <summary>Axis-aligned minimum corner of the navmesh's bounds.</summary>
    public readonly Vector2 BoundsMin;

    /// <summary>Axis-aligned maximum corner of the navmesh's bounds.</summary>
    public readonly Vector2 BoundsMax;

    internal NavMeshStats2D(
        ulong estimatedBytes,
        uint vertexCount,
        uint polygonCount,
        Vector2 boundsMin,
        Vector2 boundsMax
    )
    {
        EstimatedBytes = estimatedBytes;
        VertexCount = vertexCount;
        PolygonCount = polygonCount;
        BoundsMin = boundsMin;
        BoundsMax = boundsMax;
    }
}
