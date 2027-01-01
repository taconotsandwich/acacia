using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

/// <summary>
/// How a <see cref="SpatialMap3D{T}"/> subdivides its octree. An unset configuration
/// (<c>default</c>) holds the defaults.
/// </summary>
public struct SpatialMapConfig3D
{
    private const int DefaultMaxLeafElements = 16;
    private const int DefaultMaxDepth = 8;

    private Aabb3D? _bounds;
    private int? _maxLeafElements;
    private int? _maxDepth;

    /// <summary>
    /// World-space bounds of the root octant: -1024 to 1024 on each axis by default. Elements
    /// outside the bounds are stored at the root, kept but not spatially pruned.
    /// </summary>
    public Aabb3D Bounds
    {
        readonly get => _bounds ?? Aabb3D.FromMinMax(new Vector3(-1024f), new Vector3(1024f));
        set => _bounds = value;
    }

    /// <summary>How many elements a leaf holds before it subdivides: 16 by default.</summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not positive.</exception>
    public int MaxLeafElements
    {
        readonly get => _maxLeafElements ?? DefaultMaxLeafElements;
        set =>
            _maxLeafElements =
                value > 0
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(MaxLeafElements), value, "Must be positive.");
    }

    /// <summary>
    /// The deepest an octant may subdivide, which bounds subdivision for tightly overlapping
    /// elements: 8 by default.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is negative.</exception>
    public int MaxDepth
    {
        readonly get => _maxDepth ?? DefaultMaxDepth;
        set =>
            _maxDepth =
                value >= 0
                    ? value
                    : throw new ArgumentOutOfRangeException(nameof(MaxDepth), value, "Must be non-negative.");
    }
}
