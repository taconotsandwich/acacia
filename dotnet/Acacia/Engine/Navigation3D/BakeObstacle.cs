#nullable enable
using System.Numerics;
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Input obstacle volume for <see cref="NavMeshBuilder3D.AddObstacle"/>.
/// Mirrors Rust's <c>BakeObstacle</c>.
/// </summary>
public readonly struct BakeObstacle : IEquatable<BakeObstacle>
{
    public ObstacleShape3D Shape { get; }
    public Vector3 Position { get; }
    public Quaternion Rotation { get; }

    public BakeObstacle(ObstacleShape3D shape, Vector3 position, Quaternion rotation)
    {
        NavigationGuards.RequireFinite(position, nameof(position));
        NavigationGuards.RequireFiniteRotation(rotation, nameof(rotation));
        Shape = shape;
        Position = position;
        Rotation = rotation;
    }

    public BakeObstacle(ObstacleShape3D shape, Vector3 position)
        : this(shape, position, Quaternion.Identity) { }

    internal void Validate(string name) => NavigationGuards.RequireFiniteRotation(Rotation, name);

    public bool Equals(BakeObstacle other) =>
        Shape.Equals(other.Shape) && Position.Equals(other.Position) && Rotation.Equals(other.Rotation);

    public override bool Equals(object? obj) => obj is BakeObstacle other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Shape, Position, Rotation);

    public static bool operator ==(BakeObstacle left, BakeObstacle right) => left.Equals(right);

    public static bool operator !=(BakeObstacle left, BakeObstacle right) => !left.Equals(right);
}
