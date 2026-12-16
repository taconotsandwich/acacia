namespace Acacia.Editor.Viewports;

/// <summary>One declared drawer, bound to the method the generated code names.</summary>
internal sealed record GizmoDrawerEntry(
    string Component,
    string TypeName,
    string MethodName,
    GizmoType Type,
    Action<GizmoBatchTarget> Draw
);
