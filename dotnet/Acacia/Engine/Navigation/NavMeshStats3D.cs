#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Bake-time statistics for a loaded navmesh, returned by
/// <see cref="global::Acacia.Engine.Navigation3D.NavigationWorld3D.NavmeshStats"/>. Used by the editor's Navigation
/// window to display vertex / polygon counts and a memory estimate.
/// </summary>
public readonly struct NavMeshStats3D
{
    /// <summary>Approximate in-memory size of the navmesh in bytes.</summary>
    public readonly ulong EstimatedBytes;

    /// <summary>Polygon-mesh vertex count.</summary>
    public readonly uint VertexCount;

    /// <summary>Polygon-mesh polygon count.</summary>
    public readonly uint PolygonCount;

    /// <summary>Off-mesh-link count baked into this navmesh.</summary>
    public readonly uint OffMeshLinkCount;

    /// <summary>Axis-aligned minimum corner of the navmesh's bounds.</summary>
    public readonly Vector3 BoundsMin;

    /// <summary>Axis-aligned maximum corner of the navmesh's bounds.</summary>
    public readonly Vector3 BoundsMax;

    internal NavMeshStats3D(
        ulong estimatedBytes,
        uint vertexCount,
        uint polygonCount,
        uint offMeshLinkCount,
        Vector3 boundsMin,
        Vector3 boundsMax)
    {
        EstimatedBytes = estimatedBytes;
        VertexCount = vertexCount;
        PolygonCount = polygonCount;
        OffMeshLinkCount = offMeshLinkCount;
        BoundsMin = boundsMin;
        BoundsMax = boundsMax;
    }
}
