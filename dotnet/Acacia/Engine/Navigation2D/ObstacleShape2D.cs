#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>
/// Tagged 2D obstacle shape for navigation carving and RVO avoidance.
/// Mirrors Rust's <c>ObstacleShape2D</c>.
/// </summary>
public readonly struct ObstacleShape2D : IEquatable<ObstacleShape2D>
{
    private readonly Vector2 _halfExtents;
    private readonly float _radius;

    public ObstacleShape2DKind Kind { get; }

    /// <summary>Half-extents along (x, y) when <see cref="Kind"/> is <see cref="ObstacleShape2DKind.Box"/>.</summary>
    public Vector2 HalfExtents =>
        Kind == ObstacleShape2DKind.Box
            ? Extents
            : throw new InvalidOperationException("HalfExtents is only valid when Kind is Box.");

    /// <summary>Circle radius when <see cref="Kind"/> is <see cref="ObstacleShape2DKind.Circle"/>.</summary>
    public float Radius =>
        Kind == ObstacleShape2DKind.Circle
            ? _radius
            : throw new InvalidOperationException("Radius is only valid when Kind is Circle.");

    /// <summary>Default box shape with half-extents (0.5, 0.5), matching Rust's default.</summary>
    public static ObstacleShape2D Default => default;

    /// <summary>The default value is the default box, whose half-extents no constructor wrote.</summary>
    private Vector2 Extents =>
        Kind == ObstacleShape2DKind.Box && _halfExtents == Vector2.Zero ? new Vector2(0.5f, 0.5f) : _halfExtents;

    private ObstacleShape2D(ObstacleShape2DKind kind, Vector2 halfExtents, float radius)
    {
        Kind = kind;
        _halfExtents = halfExtents;
        _radius = radius;
    }

    public static ObstacleShape2D Box(Vector2 halfExtents)
    {
        NavigationGuards.RequireFinite(halfExtents, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.X, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Y, nameof(halfExtents));
        return new ObstacleShape2D(ObstacleShape2DKind.Box, halfExtents, 0f);
    }

    public static ObstacleShape2D Circle(float radius)
    {
        NavigationGuards.RequirePositive(radius, nameof(radius));
        return new ObstacleShape2D(ObstacleShape2DKind.Circle, Vector2.Zero, radius);
    }

    public bool Equals(ObstacleShape2D other) =>
        Kind == other.Kind && Extents.Equals(other.Extents) && _radius.Equals(other._radius);

    public override bool Equals(object? obj) => obj is ObstacleShape2D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, Extents, _radius);

    public static bool operator ==(ObstacleShape2D left, ObstacleShape2D right) => left.Equals(right);

    public static bool operator !=(ObstacleShape2D left, ObstacleShape2D right) => !left.Equals(right);
}
