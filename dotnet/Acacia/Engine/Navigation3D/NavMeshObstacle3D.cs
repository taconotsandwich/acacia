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
    private readonly Vector3 _halfExtents;
    private readonly float _radius;
    private readonly float _height;

    public ObstacleShape3DKind Kind { get; }

    /// <summary>Half-extents along (x, y, z) when <see cref="Kind"/> is Box.</summary>
    public Vector3 HalfExtents =>
        Kind == ObstacleShape3DKind.Box
            ? _halfExtents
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
    public static ObstacleShape3D Default => Box(new Vector3(0.5f, 0.5f, 0.5f));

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

    internal void Validate(string name)
    {
        switch (Kind)
        {
            case ObstacleShape3DKind.Box:
                NavigationGuards.RequireFinite(_halfExtents, name);
                NavigationGuards.RequirePositive(_halfExtents.X, name);
                NavigationGuards.RequirePositive(_halfExtents.Y, name);
                NavigationGuards.RequirePositive(_halfExtents.Z, name);
                break;
            case ObstacleShape3DKind.Cylinder:
                NavigationGuards.RequirePositive(_radius, name);
                NavigationGuards.RequirePositive(_height, name);
                break;
            default:
                throw new ArgumentOutOfRangeException(name, Kind, "Unsupported 3D obstacle shape.");
        }
    }

    public bool Equals(ObstacleShape3D other) =>
        Kind == other.Kind
        && _halfExtents.Equals(other._halfExtents)
        && _radius.Equals(other._radius)
        && _height.Equals(other._height);

    public override bool Equals(object? obj) => obj is ObstacleShape3D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, _halfExtents, _radius, _height);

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
