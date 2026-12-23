using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// A single result from a <see cref="KdTree2D{T}"/> nearest-neighbor query.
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
