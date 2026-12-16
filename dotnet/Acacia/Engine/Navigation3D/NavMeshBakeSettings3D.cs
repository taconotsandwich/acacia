#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>Settings used by the 3D navmesh bake pipeline.</summary>
public struct NavMeshBakeSettings3D
{
    public float CellSize;
    public float CellHeight;
    public uint MinRegionArea;
    public uint MergeRegionArea;
    public float MaxEdgeLength;
    public float MaxSimplificationError;
    public byte MaxVertsPerPoly;
    public float DetailSampleDistance;
    public float DetailSampleMaxError;
    public bool TwoSidedSurfaces;

    /// <summary>Settings matching Rust's <c>NavMeshBakeSettings3D::default</c>.</summary>
    public static NavMeshBakeSettings3D Default =>
        new()
        {
            CellSize = 0.3f,
            CellHeight = 0.2f,
            MinRegionArea = 8,
            MergeRegionArea = 20,
            MaxEdgeLength = 12.0f,
            MaxSimplificationError = 1.3f,
            MaxVertsPerPoly = 6,
            DetailSampleDistance = 6.0f,
            DetailSampleMaxError = 1.0f,
            TwoSidedSurfaces = false,
        };

    internal readonly FfiNavMeshBakeSettings3D ToNative() =>
        new()
        {
            CellSize = CellSize,
            CellHeight = CellHeight,
            MinRegionArea = MinRegionArea,
            MergeRegionArea = MergeRegionArea,
            MaxEdgeLength = MaxEdgeLength,
            MaxSimplificationError = MaxSimplificationError,
            MaxVertsPerPoly = MaxVertsPerPoly,
            DetailSampleDistance = DetailSampleDistance,
            DetailSampleMaxError = DetailSampleMaxError,
            TwoSidedSurfaces = TwoSidedSurfaces ? (byte)1 : (byte)0,
        };
}
