#nullable enable

using System.Numerics;

namespace Acacia.Engine.Physics2D;

/// <summary>
/// Shape passed to 2D physics queries on <see cref="Physics2D"/> (shape casts and depenetration).
/// </summary>
public readonly struct QueryShape2D : IEquatable<QueryShape2D>
{
    private const byte KindCircle = 1;
    private const byte KindBox = 2;
    private const byte KindCapsule = 3;

    private readonly byte _kind;
    private readonly float _a;
    private readonly float _b;

    private QueryShape2D(byte kind, float a, float b)
    {
        _kind = kind;
        _a = a;
        _b = b;
    }

    /// <summary>Create a circle query shape with the given positive <paramref name="radius"/>.</summary>
    public static QueryShape2D Circle(float radius) =>
        new(KindCircle, PhysicsGuards.RequirePositive(radius, nameof(radius)), 0f);

    /// <summary>Create a box query shape with positive <paramref name="halfExtents"/>.</summary>
    public static QueryShape2D Box(Vector2 halfExtents)
    {
        halfExtents = PhysicsGuards.RequirePositive(halfExtents, nameof(halfExtents));
        return new(KindBox, halfExtents.X, halfExtents.Y);
    }

    /// <summary>
    /// Create a Y-aligned 2D capsule query shape with non-negative <paramref name="halfHeight"/>
    /// and positive <paramref name="radius"/>.
    /// </summary>
    public static QueryShape2D Capsule(float halfHeight, float radius) =>
        new(
            KindCapsule,
            PhysicsGuards.RequireNonNegative(halfHeight, nameof(halfHeight)),
            PhysicsGuards.RequirePositive(radius, nameof(radius))
        );

    internal FfiQueryShape2D ToFfi(string paramName)
    {
        if (_kind is < KindCircle or > KindCapsule)
            throw new ArgumentException("QueryShape2D must be created with Circle, Box, or Capsule.", paramName);

        return new FfiQueryShape2D
        {
            Kind = (byte)(_kind - 1),
            Pad0 = 0,
            Pad1 = 0,
            Pad2 = 0,
            A = _a,
            B = _b,
        };
    }

    public bool Equals(QueryShape2D other) => _kind == other._kind && _a.Equals(other._a) && _b.Equals(other._b);

    public override bool Equals(object? obj) => obj is QueryShape2D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_kind, _a, _b);

    public static bool operator ==(QueryShape2D left, QueryShape2D right) => left.Equals(right);

    public static bool operator !=(QueryShape2D left, QueryShape2D right) => !left.Equals(right);
}
