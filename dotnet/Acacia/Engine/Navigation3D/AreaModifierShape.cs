#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Volume shape applied by a <see cref="BakeAreaModifier"/>.
/// Mirrors Rust's <c>AreaModifierShape</c>.
/// </summary>
public readonly struct AreaModifierShape : IEquatable<AreaModifierShape>
{
    private readonly Vector3 _halfExtents;
    private readonly float _radius;

    public AreaModifierShapeKind Kind { get; }

    /// <summary>Half-extents along (x, y, z) when <see cref="Kind"/> is Box.</summary>
    public Vector3 HalfExtents =>
        Kind == AreaModifierShapeKind.Box
            ? Extents
            : throw new InvalidOperationException("HalfExtents is only valid when Kind is Box.");

    /// <summary>Sphere radius when <see cref="Kind"/> is Sphere.</summary>
    public float Radius =>
        Kind == AreaModifierShapeKind.Sphere
            ? _radius
            : throw new InvalidOperationException("Radius is only valid when Kind is Sphere.");

    /// <summary>Default box shape with unit half-extents, matching Rust's default.</summary>
    public static AreaModifierShape Default => default;

    /// <summary>The default value is the default box, whose half-extents no constructor wrote.</summary>
    private Vector3 Extents =>
        Kind == AreaModifierShapeKind.Box && _halfExtents == Vector3.Zero ? new Vector3(1f, 1f, 1f) : _halfExtents;

    private AreaModifierShape(AreaModifierShapeKind kind, Vector3 halfExtents, float radius)
    {
        Kind = kind;
        _halfExtents = halfExtents;
        _radius = radius;
    }

    public static AreaModifierShape Box(Vector3 halfExtents)
    {
        NavigationGuards.RequireFinite(halfExtents, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.X, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Y, nameof(halfExtents));
        NavigationGuards.RequirePositive(halfExtents.Z, nameof(halfExtents));
        return new AreaModifierShape(AreaModifierShapeKind.Box, halfExtents, 0f);
    }

    public static AreaModifierShape Sphere(float radius)
    {
        NavigationGuards.RequirePositive(radius, nameof(radius));
        return new AreaModifierShape(AreaModifierShapeKind.Sphere, Vector3.Zero, radius);
    }

    public bool Equals(AreaModifierShape other) =>
        Kind == other.Kind && Extents.Equals(other.Extents) && _radius.Equals(other._radius);

    public override bool Equals(object? obj) => obj is AreaModifierShape other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, Extents, _radius);

    public static bool operator ==(AreaModifierShape left, AreaModifierShape right) => left.Equals(right);

    public static bool operator !=(AreaModifierShape left, AreaModifierShape right) => !left.Equals(right);
}
