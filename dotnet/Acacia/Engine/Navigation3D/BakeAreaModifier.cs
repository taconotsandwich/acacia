#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>Variant discriminator for <see cref="AreaModifierShape"/>.</summary>
public enum AreaModifierShapeKind
{
    Box = 0,
    Sphere = 1,
}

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
            ? _halfExtents
            : throw new InvalidOperationException("HalfExtents is only valid when Kind is Box.");

    /// <summary>Sphere radius when <see cref="Kind"/> is Sphere.</summary>
    public float Radius =>
        Kind == AreaModifierShapeKind.Sphere
            ? _radius
            : throw new InvalidOperationException("Radius is only valid when Kind is Sphere.");

    /// <summary>Default box shape with unit half-extents, matching Rust's default.</summary>
    public static AreaModifierShape Default => Box(Vector3.One);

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

    internal void Validate(string name)
    {
        switch (Kind)
        {
            case AreaModifierShapeKind.Box:
                NavigationGuards.RequireFinite(_halfExtents, name);
                NavigationGuards.RequirePositive(_halfExtents.X, name);
                NavigationGuards.RequirePositive(_halfExtents.Y, name);
                NavigationGuards.RequirePositive(_halfExtents.Z, name);
                break;
            case AreaModifierShapeKind.Sphere:
                NavigationGuards.RequirePositive(_radius, name);
                break;
            default:
                throw new ArgumentOutOfRangeException(name, Kind, "Unsupported area modifier shape.");
        }
    }

    public bool Equals(AreaModifierShape other) =>
        Kind == other.Kind && _halfExtents.Equals(other._halfExtents) && _radius.Equals(other._radius);

    public override bool Equals(object? obj) => obj is AreaModifierShape other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, _halfExtents, _radius);

    public static bool operator ==(AreaModifierShape left, AreaModifierShape right) => left.Equals(right);

    public static bool operator !=(AreaModifierShape left, AreaModifierShape right) => !left.Equals(right);
}

/// <summary>
/// Bake-time area override applied to walkable cells inside a volume.
/// Mirrors Rust's <c>BakeAreaModifier</c>.
/// </summary>
public readonly struct BakeAreaModifier : IEquatable<BakeAreaModifier>
{
    public byte Area { get; }
    public AreaModifierShape Shape { get; }
    public Vector3 TransformPos { get; }
    public Quaternion TransformRot { get; }

    public BakeAreaModifier(byte area, AreaModifierShape shape, Vector3 transformPos, Quaternion transformRot)
    {
        NavigationGuards.RequireAreaIndex(area, nameof(area));
        shape.Validate(nameof(shape));
        NavigationGuards.RequireFinite(transformPos, nameof(transformPos));
        RequireFiniteRotation(transformRot, nameof(transformRot));
        Area = area;
        Shape = shape;
        TransformPos = transformPos;
        TransformRot = transformRot;
    }

    public BakeAreaModifier(byte area, AreaModifierShape shape, Vector3 transformPos)
        : this(area, shape, transformPos, Quaternion.Identity)
    {
    }

    /// <summary>
    /// Construct an axis-aligned box area modifier covering <c>[min, max]</c>.
    /// </summary>
    public static BakeAreaModifier FromBounds(Vector3 min, Vector3 max, byte areaId)
    {
        NavigationGuards.RequireFinite(min, nameof(min));
        NavigationGuards.RequireFinite(max, nameof(max));
        Vector3 lo = Vector3.Min(min, max);
        Vector3 hi = Vector3.Max(min, max);
        Vector3 halfExtents = (hi - lo) * 0.5f;
        Vector3 center = (lo + hi) * 0.5f;
        return new BakeAreaModifier(areaId, AreaModifierShape.Box(halfExtents), center, Quaternion.Identity);
    }

    internal void Validate(string name)
    {
        NavigationGuards.RequireAreaIndex(Area, name);
        Shape.Validate(name);
        NavigationGuards.RequireFinite(TransformPos, name);
        RequireFiniteRotation(TransformRot, name);
    }

    private static void RequireFiniteRotation(Quaternion rotation, string name)
    {
        if (!float.IsFinite(rotation.X)
            || !float.IsFinite(rotation.Y)
            || !float.IsFinite(rotation.Z)
            || !float.IsFinite(rotation.W)
            || rotation.LengthSquared() <= 0f)
        {
            throw new ArgumentOutOfRangeException(name, rotation, "Rotation must be a finite non-zero quaternion.");
        }
    }

    public bool Equals(BakeAreaModifier other) =>
        Area == other.Area
        && Shape.Equals(other.Shape)
        && TransformPos.Equals(other.TransformPos)
        && TransformRot.Equals(other.TransformRot);

    public override bool Equals(object? obj) => obj is BakeAreaModifier other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Area, Shape, TransformPos, TransformRot);

    public static bool operator ==(BakeAreaModifier left, BakeAreaModifier right) => left.Equals(right);

    public static bool operator !=(BakeAreaModifier left, BakeAreaModifier right) => !left.Equals(right);
}
