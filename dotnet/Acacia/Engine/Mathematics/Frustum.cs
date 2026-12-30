using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A view frustum defined by six inward-facing planes: Left, Right, Bottom, Top, Near, Far.
/// </summary>
public readonly struct Frustum : IEquatable<Frustum>
{
    /// <summary>Left clipping plane.</summary>
    public Plane Left { get; }

    /// <summary>Right clipping plane.</summary>
    public Plane Right { get; }

    /// <summary>Bottom clipping plane.</summary>
    public Plane Bottom { get; }

    /// <summary>Top clipping plane.</summary>
    public Plane Top { get; }

    /// <summary>Near clipping plane.</summary>
    public Plane Near { get; }

    /// <summary>Far clipping plane.</summary>
    public Plane Far { get; }

    /// <summary>Constructs a frustum from its six inward-facing planes (Left, Right, Bottom, Top, Near, Far).</summary>
    public Frustum(Plane left, Plane right, Plane bottom, Plane top, Plane near, Plane far)
    {
        Left = left;
        Right = right;
        Bottom = bottom;
        Top = top;
        Near = near;
        Far = far;
    }

    /// <summary>Constructs a frustum from six planes in Left, Right, Bottom, Top, Near, Far order.</summary>
    public Frustum(ReadOnlySpan<Plane> planes)
    {
        if (planes.Length != 6)
            throw new ArgumentException("Frustum requires exactly six planes.", nameof(planes));
        Left = planes[0];
        Right = planes[1];
        Bottom = planes[2];
        Top = planes[3];
        Near = planes[4];
        Far = planes[5];
    }

    /// <summary>
    /// Extracts normalized inward-facing frustum planes from a row-vector view-projection matrix
    /// (<see cref="Matrix4x4"/> in <c>System.Numerics</c> convention, <c>v * vp</c>), assuming
    /// the engine's <c>[0, 1]</c> clip-space depth convention (<c>0 &lt;= z &lt;= w</c>).
    /// </summary>
    public static Frustum FromViewProj(Matrix4x4 viewProj)
    {
        var col0 = new Vector4(viewProj.M11, viewProj.M21, viewProj.M31, viewProj.M41);
        var col1 = new Vector4(viewProj.M12, viewProj.M22, viewProj.M32, viewProj.M42);
        var col2 = new Vector4(viewProj.M13, viewProj.M23, viewProj.M33, viewProj.M43);
        var col3 = new Vector4(viewProj.M14, viewProj.M24, viewProj.M34, viewProj.M44);

        return new Frustum(
            PlaneFromClipRow(col3 + col0),
            PlaneFromClipRow(col3 - col0),
            PlaneFromClipRow(col3 + col1),
            PlaneFromClipRow(col3 - col1),
            PlaneFromClipRow(col2),
            PlaneFromClipRow(col3 - col2)
        );
    }

    /// <summary>Returns <c>true</c> if the sphere overlaps or lies inside the frustum.</summary>
    public bool ContainsSphere(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        return Left.SignedDistance(center) >= -radius
            && Right.SignedDistance(center) >= -radius
            && Bottom.SignedDistance(center) >= -radius
            && Top.SignedDistance(center) >= -radius
            && Near.SignedDistance(center) >= -radius
            && Far.SignedDistance(center) >= -radius;
    }

    /// <summary>Conservative frustum-AABB overlap test using the p-vertex method.</summary>
    public bool IntersectsAabb(Aabb3D aabb)
    {
        if (aabb.IsEmpty)
            return false;

        return IntersectsPlane(Left, aabb)
            && IntersectsPlane(Right, aabb)
            && IntersectsPlane(Bottom, aabb)
            && IntersectsPlane(Top, aabb)
            && IntersectsPlane(Near, aabb)
            && IntersectsPlane(Far, aabb);
    }

    public Plane this[int index] =>
        index switch
        {
            0 => Left,
            1 => Right,
            2 => Bottom,
            3 => Top,
            4 => Near,
            5 => Far,
            _ => throw new ArgumentOutOfRangeException(nameof(index), index, "Frustum plane index must be in [0, 5]."),
        };

    public bool Equals(Frustum other) =>
        Left.Equals(other.Left)
        && Right.Equals(other.Right)
        && Bottom.Equals(other.Bottom)
        && Top.Equals(other.Top)
        && Near.Equals(other.Near)
        && Far.Equals(other.Far);

    public override bool Equals(object? obj) => obj is Frustum other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Left, Right, Bottom, Top, Near, Far);

    public static bool operator ==(Frustum left, Frustum right) => left.Equals(right);

    public static bool operator !=(Frustum left, Frustum right) => !left.Equals(right);

    private static Plane PlaneFromClipRow(Vector4 row)
    {
        var normal = new Vector3(row.X, row.Y, row.Z);
        float length = normal.Length();
        if (length > 0.0f)
            return new Plane(normal / length, row.W / length);
        return new Plane(normal, row.W);
    }

    private static bool IntersectsPlane(Plane plane, Aabb3D aabb)
    {
        var pVertex = new Vector3(
            plane.Normal.X >= 0.0f ? aabb.Max.X : aabb.Min.X,
            plane.Normal.Y >= 0.0f ? aabb.Max.Y : aabb.Min.Y,
            plane.Normal.Z >= 0.0f ? aabb.Max.Z : aabb.Min.Z
        );
        return plane.SignedDistance(pVertex) >= 0.0f;
    }
}
