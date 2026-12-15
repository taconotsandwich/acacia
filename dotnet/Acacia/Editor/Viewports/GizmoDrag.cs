using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine.Rendering;

namespace Acacia.Editor.Viewports;

public sealed record GizmoDrag(
    GizmoDragPhase Phase,
    ViewportTool Tool,
    IReadOnlyList<NodeRef> Targets,
    Vector3 WorldDelta,
    Quaternion RotationDelta,
    Vector3 ScaleDelta
);
