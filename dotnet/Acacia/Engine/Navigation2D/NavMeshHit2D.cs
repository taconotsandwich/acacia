#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// Result of <c>NavigationWorld2D.SamplePosition</c>: the nearest point on the
/// navmesh and the area at that point.
/// </summary>
public readonly struct NavMeshHit2D
{
    /// <summary>The world-space hit position.</summary>
    public Vector2 Position { get; }

    /// <summary>The surface normal projected into 2D navigation space.</summary>
    public Vector2 Normal { get; }

    /// <summary>The distance from the query origin to the hit point.</summary>
    public float Distance { get; }

    /// <summary>The navmesh polygon at the hit point.</summary>
    public uint PolygonIndex { get; }

    /// <summary>The navmesh area at the hit point.</summary>
    public NavAreaId Area { get; }

    internal NavMeshHit2D(Vector2 position, Vector2 normal, float distance, uint polygonIndex, NavAreaId area)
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
