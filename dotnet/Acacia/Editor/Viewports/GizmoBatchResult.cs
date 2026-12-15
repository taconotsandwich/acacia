namespace Acacia.Editor.Viewports;

internal sealed record GizmoBatchResult(IReadOnlyList<GizmoShape> Shapes, IReadOnlyList<string> Errors);
