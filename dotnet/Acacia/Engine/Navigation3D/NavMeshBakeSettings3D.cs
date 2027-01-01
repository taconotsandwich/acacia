#nullable enable
using Acacia.Engine.Navigation;

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Settings used by the 3D navmesh bake pipeline. Every property reads as its default until it is set, and its
/// setter throws <see cref="ArgumentOutOfRangeException"/> for a value a bake refuses.
/// </summary>
public struct NavMeshBakeSettings3D
{
    private float? _cellSize;
    private float? _cellHeight;
    private int? _minRegionArea;
    private int? _mergeRegionArea;
    private float? _maxEdgeLength;
    private float? _maxSimplificationError;
    private int? _maxVertsPerPoly;
    private float? _detailSampleDistance;
    private float? _detailSampleMaxError;

    /// <summary>Voxel cell size on the ground plane, in world units; 0.3 by default.</summary>
    public float CellSize
    {
        readonly get => _cellSize ?? 0.3f;
        set
        {
            NavigationGuards.RequirePositive(value, nameof(value));
            _cellSize = value;
        }
    }

    /// <summary>Voxel cell height, in world units; 0.2 by default.</summary>
    public float CellHeight
    {
        readonly get => _cellHeight ?? 0.2f;
        set
        {
            NavigationGuards.RequirePositive(value, nameof(value));
            _cellHeight = value;
        }
    }

    /// <summary>The fewest cells a region keeps; smaller regions go. 8 by default.</summary>
    public int MinRegionArea
    {
        readonly get => _minRegionArea ?? 8;
        set
        {
            ArgumentOutOfRangeException.ThrowIfNegative(value);
            _minRegionArea = value;
        }
    }

    /// <summary>Regions of fewer cells than this merge into a neighbor; 20 by default.</summary>
    public int MergeRegionArea
    {
        readonly get => _mergeRegionArea ?? 20;
        set
        {
            ArgumentOutOfRangeException.ThrowIfNegative(value);
            _mergeRegionArea = value;
        }
    }

    /// <summary>The longest edge a contour keeps, in world units; 12 by default, 0 for no limit.</summary>
    public float MaxEdgeLength
    {
        readonly get => _maxEdgeLength ?? 12f;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _maxEdgeLength = value;
        }
    }

    /// <summary>How far a simplified contour strays from the cells, in cells; 1.3 by default.</summary>
    public float MaxSimplificationError
    {
        readonly get => _maxSimplificationError ?? 1.3f;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _maxSimplificationError = value;
        }
    }

    /// <summary>The most vertices of a polygon, 3 to 6; 6 by default.</summary>
    public int MaxVertsPerPoly
    {
        readonly get => _maxVertsPerPoly ?? 6;
        set
        {
            if (value is < 3 or > 6)
                throw new ArgumentOutOfRangeException(nameof(value), value, "MaxVertsPerPoly must be between 3 and 6.");
            _maxVertsPerPoly = value;
        }
    }

    /// <summary>The distance between height samples, in cells; 6 by default.</summary>
    public float DetailSampleDistance
    {
        readonly get => _detailSampleDistance ?? 6f;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _detailSampleDistance = value;
        }
    }

    /// <summary>How far the surface strays from the height samples, in cell heights; 1 by default.</summary>
    public float DetailSampleMaxError
    {
        readonly get => _detailSampleMaxError ?? 1f;
        set
        {
            NavigationGuards.RequireNonNegative(value, nameof(value));
            _detailSampleMaxError = value;
        }
    }

    /// <summary>Whether surfaces are walkable from both sides; false by default.</summary>
    public bool TwoSidedSurfaces { get; set; }

    /// <summary>Settings matching Rust's <c>NavMeshBakeSettings3D::default</c>.</summary>
    public static NavMeshBakeSettings3D Default => default;

    internal readonly FfiNavMeshBakeSettings3D ToNative() =>
        new()
        {
            CellSize = CellSize,
            CellHeight = CellHeight,
            MinRegionArea = (uint)MinRegionArea,
            MergeRegionArea = (uint)MergeRegionArea,
            MaxEdgeLength = MaxEdgeLength,
            MaxSimplificationError = MaxSimplificationError,
            MaxVertsPerPoly = (byte)MaxVertsPerPoly,
            DetailSampleDistance = DetailSampleDistance,
            DetailSampleMaxError = DetailSampleMaxError,
            TwoSidedSurfaces = TwoSidedSurfaces ? (byte)1 : (byte)0,
        };
}
