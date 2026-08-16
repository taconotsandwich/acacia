using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

using Acacia.Engine;

namespace Acacia.Engine.Collections;

/// <summary>
/// An axis-aligned bounding box defined by its minimum and maximum corners.
/// Layout-compatible with the native <c>FfiAabb3D</c> struct (two contiguous <see cref="Vector3"/>s).
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct Aabb3D : IEquatable<Aabb3D>
{
    /// <summary>The minimum corner of the box.</summary>
    public Vector3 Min { get; }

    /// <summary>The maximum corner of the box.</summary>
    public Vector3 Max { get; }

    /// <summary>Construct an AABB from min and max corners.</summary>
    public Aabb3D(Vector3 min, Vector3 max)
    {
        RuntimeReferenceGuards.RequireFinite(min, nameof(min));
        RuntimeReferenceGuards.RequireFinite(max, nameof(max));
        if (min.X > max.X || min.Y > max.Y || min.Z > max.Z)
            throw new ArgumentException($"{nameof(min)} must be less than or equal to {nameof(max)} componentwise.", nameof(min));

        Min = min;
        Max = max;
    }

    /// <summary>Construct an AABB from explicit min and max corners.</summary>
    public static Aabb3D FromMinMax(Vector3 min, Vector3 max) => new(min, max);

    /// <summary>Construct an AABB centered at <paramref name="center"/> with the given symmetric half-extents.</summary>
    public static Aabb3D FromCenterHalfExtents(Vector3 center, Vector3 halfExtents)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        RuntimeReferenceGuards.RequireFinite(halfExtents, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.X, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.Y, nameof(halfExtents));
        RuntimeReferenceGuards.RequireNonNegative(halfExtents.Z, nameof(halfExtents));
        return new(center - halfExtents, center + halfExtents);
    }

    /// <summary>The geometric center of the box.</summary>
    public Vector3 Center => (Min + Max) * 0.5f;

    /// <summary>The full extents (Max - Min) of the box.</summary>
    public Vector3 Extents => Max - Min;

    /// <summary>The symmetric half-extents (Extents * 0.5) of the box.</summary>
    public Vector3 HalfExtents => (Max - Min) * 0.5f;

    /// <summary>Whether <paramref name="point"/> lies inside the box (inclusive of faces).</summary>
    public bool Contains(Vector3 point)
    {
        RuntimeReferenceGuards.RequireFinite(point, nameof(point));
        return point.X >= Min.X && point.Y >= Min.Y && point.Z >= Min.Z
            && point.X <= Max.X && point.Y <= Max.Y && point.Z <= Max.Z;
    }

    /// <summary>Whether this box overlaps <paramref name="other"/> (inclusive of touching faces).</summary>
    public bool Intersects(Aabb3D other)
        => Min.X <= other.Max.X && Max.X >= other.Min.X
        && Min.Y <= other.Max.Y && Max.Y >= other.Min.Y
        && Min.Z <= other.Max.Z && Max.Z >= other.Min.Z;

    /// <summary>The union of this box with <paramref name="other"/>.</summary>
    public Aabb3D Union(Aabb3D other)
        => new(Vector3.Min(Min, other.Min), Vector3.Max(Max, other.Max));

    /// <inheritdoc/>
    public bool Equals(Aabb3D other) => Min.Equals(other.Min) && Max.Equals(other.Max);

    /// <inheritdoc/>
    public override bool Equals(object? obj) => obj is Aabb3D other && Equals(other);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(Min, Max);

    /// <inheritdoc/>
    public override string ToString() => $"Aabb3D(min={Min}, max={Max})";

    public static bool operator ==(Aabb3D left, Aabb3D right) => left.Equals(right);
    public static bool operator !=(Aabb3D left, Aabb3D right) => !left.Equals(right);

    /// <summary>Reinterpret this <see cref="Aabb3D"/> as the FFI struct without copying.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal FfiAabb3D AsFfi() => Unsafe.As<Aabb3D, FfiAabb3D>(ref Unsafe.AsRef(in this));
}
