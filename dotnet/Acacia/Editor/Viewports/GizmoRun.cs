namespace Acacia.Editor.Viewports;

internal sealed record GizmoRun(string TypeName, string Method, IReadOnlyList<int> Targets);
