#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Result of a navmesh spatial query (<c>NavigationWorld3D.SamplePosition</c>,
/// <c>NavigationWorld3D.Raycast</c>). Reports the hit point on the navmesh
/// surface and the area type at that point.
/// </summary>
public readonly struct NavMeshHit3D
{
    /// <summary>The world-space hit position.</summary>
    public Vector3 Position { get; }

    /// <summary>The surface normal at the hit point.</summary>
    public Vector3 Normal { get; }

    /// <summary>The distance from the query origin to the hit point.</summary>
    public float Distance { get; }

    /// <summary>
    /// The navmesh polygon at the hit point, or <see cref="uint.MaxValue"/>
    /// when the query does not name one (a raycast exit point).
    /// </summary>
    public uint PolygonIndex { get; }

    /// <summary>The navmesh area at the hit point.</summary>
    public NavAreaId Area { get; }

    internal NavMeshHit3D(Vector3 position, Vector3 normal, float distance, uint polygonIndex, NavAreaId area)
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
