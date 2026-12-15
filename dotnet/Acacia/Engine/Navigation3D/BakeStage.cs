#nullable enable

namespace Acacia.Engine.Navigation3D;

/// <summary>
/// Discrete bake pipeline stages reported by
/// <see cref="NavMeshBuilder3D.WithProgressCallback"/>.
/// Mirrors Rust's <c>BakeStage</c>.
/// </summary>
public enum BakeStage : byte
{
    Voxelize = 0,
    BuildRegions = 1,
    TraceContours = 2,
    PolygonMesh = 3,
    DetailMesh = 4,
    Complete = 5,
}
