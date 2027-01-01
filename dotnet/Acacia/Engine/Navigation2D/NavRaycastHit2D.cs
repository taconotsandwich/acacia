#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Where and why a <c>NavigationWorld2D.Raycast</c> stopped before its end point.</summary>
public readonly struct NavRaycastHit2D
{
    /// <summary>
    /// The last walkable point on the way, in world space; the start point when the ray could not begin.
    /// </summary>
    public Vector2 Point { get; }

    /// <summary>
    /// The direction out of the navmesh across the edge; zero when <see cref="Reason"/> is not an edge.
    /// </summary>
    public Vector2 Normal { get; }

    /// <summary>The distance from the start of the ray to <see cref="Point"/>.</summary>
    public float Distance { get; }

    /// <summary>Why the ray stopped.</summary>
    public NavRaycastReason Reason { get; }

    internal NavRaycastHit2D(Vector2 point, Vector2 normal, float distance, NavRaycastReason reason)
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
