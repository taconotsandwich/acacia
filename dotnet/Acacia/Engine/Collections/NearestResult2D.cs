using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// A single result from a nearest query: a <see cref="KdTree2D{T}"/> point, or the closest point of
/// a <see cref="SpatialMap2D{T}"/> or <see cref="BvhTree2D{T}"/> element's bounds.
/// </summary>
public readonly struct NearestResult2D<T>
{
    /// <summary>The stored value at the matched point.</summary>
    public T Value { get; }

    /// <summary>The position of the matched point.</summary>
    public Vector2 Position { get; }

    /// <summary>The squared Euclidean distance from the query point to <see cref="Position"/>.</summary>
    public float DistanceSq { get; }

    /// <summary>
    /// Construct a result. Intended for use by the wrapper layer; callers receive these from query methods.
    /// </summary>
    public NearestResult2D(T value, Vector2 position, float distanceSq)
    {
        Value = value;
        Position = position;
        DistanceSq = distanceSq;
    }
}
