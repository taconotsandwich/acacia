#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// Result of a 2D navmesh spatial query. Reports the hit point in 2D world
/// coordinates and the area type at that point.
/// </summary>
public readonly struct NavMeshHit2D
{
    /// <summary>The world-space hit position.</summary>
    public Vector2 Position { get; }

    /// <summary>The surface normal projected into 2D navigation space.</summary>
    public Vector2 Normal { get; }

    /// <summary>The distance from the query origin to the hit point.</summary>
    public float Distance { get; }

    /// <summary>
    /// The navmesh polygon at the hit point, or <see cref="uint.MaxValue"/>
    /// when the query does not name one (a raycast exit point).
    /// </summary>
    public uint PolygonIndex { get; }

    /// <summary>The navmesh area at the hit point.</summary>
    public NavAreaId Area { get; }

    internal NavMeshHit2D(Vector2 position, Vector2 normal, float distance, uint polygonIndex, NavAreaId area)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFinite(normal, nameof(normal));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        NavigationGuards.RequireArea(area, nameof(area));
        Position = position;
        Normal = normal;
        Distance = distance;
        PolygonIndex = polygonIndex;
        Area = area;
    }
}
