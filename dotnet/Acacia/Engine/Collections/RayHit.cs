namespace Acacia.Engine.Collections;

/// <summary>
/// A single hit from a <see cref="BvhTree3D{T}"/> raycast, ordered by ascending <see cref="Distance"/>.
/// </summary>
public readonly struct RayHit<T>
    where T : unmanaged
{
    /// <summary>The stored value attached to the hit element.</summary>
    public T Value { get; }

    /// <summary>The distance along the ray at which the AABB was entered.</summary>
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
