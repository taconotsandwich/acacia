using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

/// <summary>
/// How a <see cref="SpatialMap2D{T}"/> subdivides its quadtree. A map reads its configuration once,
/// when it is created.
/// </summary>
public sealed class SpatialMapConfig2D
{
    private int _maxLeafElements = 16;
    private int _maxDepth = 8;

    /// <summary>
    /// World-space bounds of the root quadrant: -1024 to 1024 on each axis by default. Elements
    /// outside the bounds are stored at the root, kept but not spatially pruned.
    /// </summary>
    public Rect Bounds { get; set; } = Rect.FromMinMax(new Vector2(-1024f), new Vector2(1024f));

    /// <summary>How many elements a leaf holds before it subdivides: 16 by default.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not positive.</exception>
    public int MaxLeafElements
    {
        get => _maxLeafElements;
        set =>
            _maxLeafElements =
                value > 0
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(MaxLeafElements), value, "Must be positive.");
    }

    /// <summary>
    /// The deepest a quadrant may subdivide, which bounds subdivision for tightly overlapping
    /// elements: 8 by default.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is negative.</exception>
    public int MaxDepth
    {
        get => _maxDepth;
        set =>
            _maxDepth =
                value >= 0
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(MaxDepth), value, "Must be non-negative.");
    }
}
