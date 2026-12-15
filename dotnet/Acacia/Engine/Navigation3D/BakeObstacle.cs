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
        shape.Validate(nameof(shape));
        NavigationGuards.RequireFinite(position, nameof(position));
        RequireFiniteRotation(rotation, nameof(rotation));
        Shape = shape;
        Position = position;
        Rotation = rotation;
    }

    public BakeObstacle(ObstacleShape3D shape, Vector3 position)
        : this(shape, position, Quaternion.Identity)
    {
    }

    internal void Validate(string name)
    {
        Shape.Validate(name);
        NavigationGuards.RequireFinite(Position, name);
        RequireFiniteRotation(Rotation, name);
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

    public bool Equals(BakeObstacle other) =>
        Shape.Equals(other.Shape)
        && Position.Equals(other.Position)
        && Rotation.Equals(other.Rotation);

    public override bool Equals(object? obj) => obj is BakeObstacle other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Shape, Position, Rotation);

    public static bool operator ==(BakeObstacle left, BakeObstacle right) => left.Equals(right);

    public static bool operator !=(BakeObstacle left, BakeObstacle right) => !left.Equals(right);
}
