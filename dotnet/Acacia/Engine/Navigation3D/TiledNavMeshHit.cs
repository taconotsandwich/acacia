#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>The polygon <see cref="TiledNavMeshQuery.FindNearestPoly"/> found.</summary>
public readonly struct TiledNavMeshHit
{
    /// <summary>The polygon and the tile it is in.</summary>
    public TiledPoly Poly { get; }

    /// <summary>The point of the polygon nearest to the query position, in world space.</summary>
    public Vector3 Position { get; }

    /// <summary>The distance from the query position to <see cref="Position"/>.</summary>
    public float Distance { get; }

    internal TiledNavMeshHit(TiledPoly poly, Vector3 position, float distance)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireNonNegative(distance, nameof(distance));
        Poly = poly;
        Position = position;
        Distance = distance;
    }
}
