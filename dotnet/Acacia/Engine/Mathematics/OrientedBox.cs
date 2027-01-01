using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A solid box turned by <see cref="Rotation"/>: the points within <see cref="HalfExtents"/> of
/// <see cref="Center"/> along each of its rotated axes.
/// </summary>
public readonly struct OrientedBox : IEquatable<OrientedBox>
{
    /// <summary>The center of the box.</summary>
    public Vector3 Center { get; }

    /// <summary>Half the box's size along each of its own axes, never negative.</summary>
    public Vector3 HalfExtents { get; }

    /// <summary>The rotation from the box's own axes to world axes.</summary>
    public Quaternion Rotation { get; }

    /// <summary>
    /// A box of <paramref name="halfExtents"/> around <paramref name="center"/>, turned by
    /// <paramref name="rotation"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A number is not finite, a half extent is negative, or <paramref name="rotation"/> is zero.
    /// </exception>
    public OrientedBox(Vector3 center, Vector3 halfExtents, Quaternion rotation)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents, nameof(halfExtents));
        RuntimeReferenceGuards.RequireFinite(rotation, nameof(rotation));
        Center = center;
        HalfExtents = halfExtents;
        Rotation = rotation;
    }

    /// <summary>Whether <paramref name="point"/> lies inside the box or on its faces.</summary>
    public bool ContainsPoint(Vector3 point)
    {
        Vector3 local = Vector3.Abs(ToLocal(point));
        return local.X <= HalfExtents.X && local.Y <= HalfExtents.Y && local.Z <= HalfExtents.Z;
    }

    /// <summary>The point of the solid box closest to <paramref name="point"/>: the point itself when inside.</summary>
    public Vector3 ClosestPoint(Vector3 point)
    {
        Vector3 local = Vector3.Clamp(ToLocal(point), -HalfExtents, HalfExtents);
        return Center + Vector3.Transform(local, Rotation);
    }

    /// <summary>
    /// The eight corners of the box: bit 0 of the index picks the positive X face, bit 1 the
    /// positive Y face and bit 2 the positive Z face.
    /// </summary>
    public Vector3[] Corners()
    {
        var corners = new Vector3[8];
        for (int index = 0; index < corners.Length; index++)
        {
            var local = new Vector3(
                (index & 1) == 0 ? -HalfExtents.X : HalfExtents.X,
                (index & 2) == 0 ? -HalfExtents.Y : HalfExtents.Y,
                (index & 4) == 0 ? -HalfExtents.Z : HalfExtents.Z
            );
            corners[index] = Center + Vector3.Transform(local, Rotation);
        }

        return corners;
    }

    /// <summary>The point in the box's own frame: centered on it and turned back by its rotation.</summary>
    internal Vector3 ToLocal(Vector3 point) => Vector3.Transform(point - Center, Quaternion.Conjugate(Rotation));

    public bool Equals(OrientedBox other) =>
        Center == other.Center && HalfExtents == other.HalfExtents && Rotation == other.Rotation;

    public override bool Equals(object? obj) => obj is OrientedBox other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Center, HalfExtents, Rotation);

    public override string ToString() =>
        $"OrientedBox(Center={Center}, HalfExtents={HalfExtents}, Rotation={Rotation})";

    public static bool operator ==(OrientedBox left, OrientedBox right) => left.Equals(right);

    public static bool operator !=(OrientedBox left, OrientedBox right) => !left.Equals(right);
}
