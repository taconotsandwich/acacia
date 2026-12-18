#nullable enable

using System.Numerics;

namespace Acacia.Engine.Physics3D;

/// <summary>Shape passed to 3D physics queries such as <see cref="Physics3D.Depenetration"/>.</summary>
public readonly struct QueryShape3D : IEquatable<QueryShape3D>
{
    private const byte KindSphere = 1;
    private const byte KindBox = 2;
    private const byte KindCapsule = 3;

    private readonly byte _kind;
    private readonly float _a;
    private readonly float _b;
    private readonly float _c;

    private QueryShape3D(byte kind, float a, float b, float c)
    {
        _kind = kind;
        _a = a;
        _b = b;
        _c = c;
    }

    /// <summary>Create a sphere query shape with the given positive <paramref name="radius"/>.</summary>
    public static QueryShape3D Sphere(float radius) =>
        new(KindSphere, PhysicsGuards.RequirePositive(radius, nameof(radius)), 0f, 0f);

    /// <summary>Create a box query shape with positive <paramref name="halfExtents"/>.</summary>
    public static QueryShape3D Box(Vector3 halfExtents)
    {
        halfExtents = PhysicsGuards.RequirePositive(halfExtents, nameof(halfExtents));
        return new(KindBox, halfExtents.X, halfExtents.Y, halfExtents.Z);
    }

    /// <summary>
    /// Create a Y-aligned capsule query shape with non-negative <paramref name="halfHeight"/>
    /// and positive <paramref name="radius"/>.
    /// </summary>
    public static QueryShape3D Capsule(float halfHeight, float radius) =>
        new(
            KindCapsule,
            PhysicsGuards.RequireNonNegative(halfHeight, nameof(halfHeight)),
            PhysicsGuards.RequirePositive(radius, nameof(radius)),
            0f
        );

    internal FfiQueryShape3D ToFfi(string paramName)
    {
        if (_kind is < KindSphere or > KindCapsule)
            throw new ArgumentException("QueryShape3D must be created with Sphere, Box, or Capsule.", paramName);

        return new FfiQueryShape3D
        {
            Kind = (byte)(_kind - 1),
            Pad0 = 0,
            Pad1 = 0,
            Pad2 = 0,
            A = _a,
            B = _b,
            C = _c,
        };
    }

    public bool Equals(QueryShape3D other) =>
        _kind == other._kind && _a.Equals(other._a) && _b.Equals(other._b) && _c.Equals(other._c);

    public override bool Equals(object? obj) => obj is QueryShape3D other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_kind, _a, _b, _c);

    public static bool operator ==(QueryShape3D left, QueryShape3D right) => left.Equals(right);

    public static bool operator !=(QueryShape3D left, QueryShape3D right) => !left.Equals(right);
}
