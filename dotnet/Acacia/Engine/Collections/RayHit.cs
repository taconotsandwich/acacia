namespace Acacia.Engine.Collections;

/// <summary>
/// A raycast hit from a <see cref="BvhTree2D{T}"/>, <see cref="BvhTree3D{T}"/>, <see cref="SpatialMap2D{T}"/>
/// or <see cref="SpatialMap3D{T}"/>: the element's value and where the ray entered its bounds.
/// </summary>
public readonly struct RayHit<T>
{
    /// <summary>The stored value attached to the hit element.</summary>
    public T Value { get; }

    /// <summary>
    /// The distance along the ray, in multiples of its direction, at which it entered the element's
    /// bounds; 0 when it started inside.
    /// </summary>
    public float Distance { get; }

    /// <summary>
    /// Construct a hit. Intended for use by the wrapper layer; callers receive these from raycast methods.
    /// </summary>
    public RayHit(T value, float distance)
    {
        Value = value;
        Distance = distance;
    }
}
