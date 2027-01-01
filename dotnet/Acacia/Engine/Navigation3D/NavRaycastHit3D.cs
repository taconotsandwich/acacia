#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>Where and why a <c>NavigationWorld3D.Raycast</c> stopped before its end point.</summary>
public readonly struct NavRaycastHit3D
{
    /// <summary>
    /// The last walkable point on the way, in world space; the start point when the ray could not begin.
    /// </summary>
    public Vector3 Point { get; }

    /// <summary>
    /// The direction out of the navmesh across the edge; zero when <see cref="Reason"/> is not an edge.
    /// </summary>
    public Vector3 Normal { get; }

    /// <summary>The distance from the start of the ray to <see cref="Point"/>.</summary>
    public float Distance { get; }

    /// <summary>Why the ray stopped.</summary>
    public NavRaycastReason Reason { get; }

    internal NavRaycastHit3D(Vector3 point, Vector3 normal, float distance, NavRaycastReason reason)
    {
        NavigationGuards.RequireFinite(point, nameof(point));
        NavigationGuards.RequireFinite(normal, nameof(normal));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        Point = point;
        Normal = normal;
        Distance = distance;
        Reason = reason;
    }
}
