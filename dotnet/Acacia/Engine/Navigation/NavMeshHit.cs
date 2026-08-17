#nullable enable
using System.Numerics;

namespace Acacia.Engine.Navigation;

/// <summary>
/// Result of a navmesh spatial query (<c>NavMesh3D.SamplePosition</c>,
/// <c>NavMesh3D.Raycast</c>). Reports the hit point on the navmesh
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

    /// <summary>The navmesh area at the hit point.</summary>
    public int Area { get; }

    internal NavMeshHit3D(Vector3 position, Vector3 normal, float distance, int area)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFinite(normal, nameof(normal));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        NavigationGuards.RequireAreaIndex(area, nameof(area));
        Position = position;
        Normal = normal;
        Distance = distance;
        Area = area;
    }
}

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

    /// <summary>The navmesh area at the hit point.</summary>
    public int Area { get; }

    internal NavMeshHit2D(Vector2 position, Vector2 normal, float distance, int area)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFinite(normal, nameof(normal));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        NavigationGuards.RequireAreaIndex(area, nameof(area));
        Position = position;
        Normal = normal;
        Distance = distance;
        Area = area;
    }
}
