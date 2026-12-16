#nullable enable

namespace Acacia.Engine.Gizmos;

/// <summary>Depth testing mode for gizmo primitives.</summary>
public enum GizmoDepthMode : byte
{
    DepthTested = 0,
    Occluded = 1,
    Overlay = 2,
}
