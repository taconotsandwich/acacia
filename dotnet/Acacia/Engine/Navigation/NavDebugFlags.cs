#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Bitfield selecting which navigation debug visualization layers are drawn
/// by the editor's nav overlay. Mirrors the Rust
/// <c>acacia_navigation::debug::NavDebugFlags</c> bitfield. Combine values with
/// <c>|</c>.
/// </summary>
[Flags]
internal enum NavDebugFlags : uint
{
    None = 0,
    WalkablePolygons = 1 << 0,
    PolygonEdges = 1 << 1,
    AreaColors = 1 << 2,
    OffMeshLinks = 1 << 3,
    AgentPaths = 1 << 4,
    AgentVelocities = 1 << 5,
    AgentRadii = 1 << 6,
    ObstacleCarve = 1 << 7,
    PreferredVsActual = 1 << 8,
    NextWaypoint = 1 << 9,
    NavMeshWireframe = 1 << 10,
    All = uint.MaxValue,
}
