#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Result of <c>NavigationWorld3D.SamplePosition</c>: the nearest point on the
/// navmesh surface and the area at that point.
/// </summary>
public readonly struct NavMeshHit3D
{
    /// <summary>The world-space hit position.</summary>
    public Vector3 Position { get; }

    /// <summary>The surface normal at the hit point.</summary>
    public Vector3 Normal { get; }

    /// <summary>The distance from the query origin to the hit point.</summary>
    public float Distance { get; }

    /// <summary>The navmesh polygon at the hit point, within its tile on a tiled navmesh.</summary>
    public int PolygonIndex { get; }

    /// <summary>The navmesh area at the hit point.</summary>
    public NavAreaId Area { get; }

    internal NavMeshHit3D(Vector3 position, Vector3 normal, float distance, int polygonIndex, NavAreaId area)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFinite(normal, nameof(normal));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        Position = position;
        Normal = normal;
        Distance = distance;
        PolygonIndex = polygonIndex;
        Area = area;
    }
}
