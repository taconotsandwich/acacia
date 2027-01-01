#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Tagged 3D obstacle shape for navigation carving and RVO avoidance.
/// Mirrors Rust's <c>ObstacleShape3D</c>.
/// </summary>
public readonly struct ObstacleShape3D : IEquatable<ObstacleShape3D>
{
    private readonly Vector3 _halfExtents;
    private readonly float _radius;
    private readonly float _height;

    public ObstacleShape3DKind Kind { get; }

    /// <summary>Half-extents along (x, y, z) when <see cref="Kind"/> is Box.</summary>
    public Vector3 HalfExtents =>
        Kind == ObstacleShape3DKind.Box
            ? Extents
            : throw new InvalidOperationException("HalfExtents is only valid when Kind is Box.");

    /// <summary>Cylinder radius when <see cref="Kind"/> is <see cref="ObstacleShape3DKind.Cylinder"/>.</summary>
    public float Radius =>
        Kind == ObstacleShape3DKind.Cylinder
            ? _radius
            : throw new InvalidOperationException("Radius is only valid when Kind is Cylinder.");

    /// <summary>Cylinder height when <see cref="Kind"/> is <see cref="ObstacleShape3DKind.Cylinder"/>.</summary>
    public float Height =>
        Kind == ObstacleShape3DKind.Cylinder
            ? _height
            : throw new InvalidOperationException("Height is only valid when Kind is Cylinder.");

    /// <summary>Default box shape with half-extents (0.5, 0.5, 0.5), matching Rust's default.</summary>
    public static ObstacleShape3D Default => default;

    /// <summary>The default value is the default box, whose half-extents no constructor wrote.</summary>
    private Vector3 Extents =>
        Kind == ObstacleShape3DKind.Box && _halfExtents == Vector3.Zero ? new Vector3(0.5f, 0.5f, 0.5f) : _halfExtents;

    private ObstacleShape3D(ObstacleShape3DKind kind, Vector3 halfExtents, float radius, float height)
    {
        Kind = kind;
        _halfExtents = halfExtents;
        _radius = radius;
        _height = height;
    }

    public static ObstacleShape3D Box(Vector3 halfExtents)
    {
        NavigationGuards.RequireFinite(halfExtents, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.X, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Y, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Z, nameof(halfExtents));
        return new ObstacleShape3D(ObstacleShape3DKind.Box, halfExtents, 0f, 0f);
    }

    public static ObstacleShape3D Cylinder(float radius, float height)
    {
        NavigationGuards.RequirePositive(radius, nameof(radius));
        NavigationGuards.RequirePositive(height, nameof(height));
        return new ObstacleShape3D(ObstacleShape3DKind.Cylinder, Vector3.Zero, radius, height);
    }

    public bool Equals(ObstacleShape3D other) =>
        Kind == other.Kind
        && Extents.Equals(other.Extents)
        && _radius.Equals(other._radius)
        && _height.Equals(other._height);

    public override bool Equals(object? obj) => obj is ObstacleShape3D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, Extents, _radius, _height);

    public static bool operator ==(ObstacleShape3D left, ObstacleShape3D right) => left.Equals(right);

    public static bool operator !=(ObstacleShape3D left, ObstacleShape3D right) => !left.Equals(right);
}
