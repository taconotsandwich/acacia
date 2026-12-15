using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>A ray defined by an origin point and a direction.</summary>
public readonly struct Ray : IEquatable<Ray>
{
    /// <summary>The starting point of the ray in world space.</summary>
    public readonly Vector3 Origin;

    /// <summary>The direction of the ray (should be normalized).</summary>
    public readonly Vector3 Direction;

    public Ray(Vector3 origin, Vector3 direction)
    {
        Origin = origin;
        Direction = direction;
    }

    /// <summary>Returns the point at the given distance along the ray.</summary>
    public Vector3 GetPoint(float distance) => Origin + Direction * distance;

    public bool Equals(Ray other) => Origin == other.Origin && Direction == other.Direction;

    public override bool Equals(object? obj) => obj is Ray r && Equals(r);

    public override int GetHashCode() => HashCode.Combine(Origin, Direction);

    public override string ToString() => $"Ray(Origin={Origin}, Direction={Direction})";

    public static bool operator ==(Ray left, Ray right) => left.Equals(right);

    public static bool operator !=(Ray left, Ray right) => !left.Equals(right);
}
