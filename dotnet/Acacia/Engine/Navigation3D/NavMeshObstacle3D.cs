#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>Variant discriminator for <see cref="ObstacleShape3D"/>.</summary>
public enum ObstacleShape3DKind
{
    Box = 0,
    Cylinder = 1,
}

/// <summary>
/// Tagged 3D obstacle shape for navigation carving and RVO avoidance.
/// Mirrors Rust's <c>ObstacleShape3D</c>.
/// </summary>
public readonly struct ObstacleShape3D : IEquatable<ObstacleShape3D>
{
    public ObstacleShape3DKind Kind { get; }

    /// <summary>Half-extents along (x, y, z) when <see cref="Kind"/> is Box.</summary>
    public Vector3 HalfExtents { get; }

    /// <summary>Cylinder radius when <see cref="Kind"/> is <see cref="ObstacleShape3DKind.Cylinder"/>.</summary>
    public float Radius { get; }

    /// <summary>Cylinder height when <see cref="Kind"/> is <see cref="ObstacleShape3DKind.Cylinder"/>.</summary>
    public float Height { get; }

    /// <summary>Default box shape with half-extents (0.5, 0.5, 0.5), matching Rust's default.</summary>
    public static ObstacleShape3D Default => Box(new Vector3(0.5f, 0.5f, 0.5f));

    private ObstacleShape3D(ObstacleShape3DKind kind, Vector3 halfExtents, float radius, float height)
    {
        Kind = kind;
        HalfExtents = halfExtents;
        Radius = radius;
        Height = height;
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

    internal void Validate(string name)
    {
        switch (Kind)
        {
            case ObstacleShape3DKind.Box:
                NavigationGuards.RequireFinite(HalfExtents, name);
                NavigationGuards.RequirePositive(HalfExtents.X, name);
                NavigationGuards.RequirePositive(HalfExtents.Y, name);
                NavigationGuards.RequirePositive(HalfExtents.Z, name);
                break;
            case ObstacleShape3DKind.Cylinder:
                NavigationGuards.RequirePositive(Radius, name);
                NavigationGuards.RequirePositive(Height, name);
                break;
            default:
                throw new ArgumentOutOfRangeException(name, Kind, "Unsupported 3D obstacle shape.");
        }
    }

    public bool Equals(ObstacleShape3D other) =>
        Kind == other.Kind
        && HalfExtents.Equals(other.HalfExtents)
        && Radius.Equals(other.Radius)
        && Height.Equals(other.Height);

    public override bool Equals(object? obj) => obj is ObstacleShape3D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, HalfExtents, Radius, Height);

    public static bool operator ==(ObstacleShape3D left, ObstacleShape3D right) => left.Equals(right);

    public static bool operator !=(ObstacleShape3D left, ObstacleShape3D right) => !left.Equals(right);
}

/// <summary>
/// Dynamic obstacle that carves into the runtime navmesh. Carving is debounced
/// by <see cref="CarveMoveThreshold"/> to avoid per-frame re-triangulation.
/// </summary>
public sealed partial class NavMeshObstacle3D : Component3D
{
    private ObstacleShape3D _shape = ObstacleShape3D.Default;
    private float _carveMoveThreshold = 0.1f;

    internal NavMeshObstacle3D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>The obstacle shape used for carving and RVO avoidance.</summary>
    public ObstacleShape3D Shape
    {
        get => _shape;
        set
        {
            value.Validate(nameof(value));
            _shape = value;
        }
    }

    /// <summary>Whether carving is enabled. When false, the obstacle only participates in RVO.</summary>
    public bool Carve { get; set; } = true;

    /// <summary>
    /// Threshold: obstacle must move more than this distance before re-carving.
    /// </summary>
    [Range(0f, 5f)]
    public float CarveMoveThreshold
    {
        get => _carveMoveThreshold;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _carveMoveThreshold = value;
        }
    }
}
