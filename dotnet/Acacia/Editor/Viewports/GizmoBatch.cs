namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatch(
    string Component,
    IReadOnlyList<GizmoBatchTarget> Targets,
    IReadOnlyList<GizmoRun> Runs
);
