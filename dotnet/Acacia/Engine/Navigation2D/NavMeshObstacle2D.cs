#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation2D;

/// <summary>Variant discriminator for <see cref="ObstacleShape2D"/>.</summary>
public enum ObstacleShape2DKind
{
    Box = 0,
    Circle = 1,
}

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
            ? _halfExtents
            : throw new InvalidOperationException("HalfExtents is only valid when Kind is Box.");

    /// <summary>Circle radius when <see cref="Kind"/> is <see cref="ObstacleShape2DKind.Circle"/>.</summary>
    public float Radius =>
        Kind == ObstacleShape2DKind.Circle
            ? _radius
            : throw new InvalidOperationException("Radius is only valid when Kind is Circle.");

    /// <summary>Default box shape with half-extents (0.5, 0.5), matching Rust's default.</summary>
    public static ObstacleShape2D Default => Box(new Vector2(0.5f, 0.5f));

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

    internal void Validate(string name)
    {
        switch (Kind)
        {
            case ObstacleShape2DKind.Box:
                NavigationGuards.RequireFinite(_halfExtents, name);
                NavigationGuards.RequirePositive(_halfExtents.X, name);
                NavigationGuards.RequirePositive(_halfExtents.Y, name);
                break;
            case ObstacleShape2DKind.Circle:
                NavigationGuards.RequirePositive(_radius, name);
                break;
            default:
                throw new ArgumentOutOfRangeException(name, Kind, "Unsupported 2D obstacle shape.");
        }
    }

    public bool Equals(ObstacleShape2D other) =>
        Kind == other.Kind && _halfExtents.Equals(other._halfExtents) && _radius.Equals(other._radius);

    public override bool Equals(object? obj) => obj is ObstacleShape2D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Kind, _halfExtents, _radius);

    public static bool operator ==(ObstacleShape2D left, ObstacleShape2D right) => left.Equals(right);

    public static bool operator !=(ObstacleShape2D left, ObstacleShape2D right) => !left.Equals(right);
}

/// <summary>Dynamic 2D obstacle that carves into the runtime navmesh.</summary>
public sealed partial class NavMeshObstacle2D : Component2D
{
    private ObstacleShape2D _shape = ObstacleShape2D.Default;
    private float _carveMoveThreshold = 0.1f;

    internal NavMeshObstacle2D(EntityRef entity)
    {
        Entity = entity;
        if (entity.Inner.Bits != 0)
            Transform2D = Transform2D.For(entity.Inner);
    }

    public ObstacleShape2D Shape
    {
        get => _shape;
        set
        {
            value.Validate(nameof(value));
            _shape = value;
        }
    }

    public bool Carve { get; set; } = true;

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
