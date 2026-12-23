using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// A single result from a nearest query: a <see cref="KdTree3D{T}"/> point, or the closest point of
/// a <see cref="SpatialMap3D{T}"/> or <see cref="BvhTree3D{T}"/> element's bounds.
/// </summary>
public readonly struct NearestResult3D<T>
{
    /// <summary>The stored value at the matched point.</summary>
    public T Value { get; }

    /// <summary>The position of the matched point.</summary>
    public Vector3 Position { get; }

    /// <summary>The squared Euclidean distance from the query point to <see cref="Position"/>.</summary>
    public float DistanceSq { get; }

    /// <summary>
    /// Construct a result. Intended for use by the wrapper layer; callers receive these from query methods.
    /// </summary>
    public NearestResult3D(T value, Vector3 position, float distanceSq)
    {
        Value = value;
        Position = position;
        DistanceSq = distanceSq;
    }
}
