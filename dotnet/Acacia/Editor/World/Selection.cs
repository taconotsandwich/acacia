namespace Acacia.Editor.World;

/// <summary>Global world-node selection facade.</summary>
public static class Selection
{
    public static IReadOnlyList<NodeRef> Nodes =>
        EditorApi.Invoke<IReadOnlyList<NodeRef>>(RouteIds.EDITOR_SESSION_SELECTION_NODES);

    public static NodeRef? Active => EditorApi.Invoke<NodeRef?>(RouteIds.EDITOR_SESSION_SELECTION_ACTIVE);

    public static void Set(NodeRef node) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_SELECTION_SET, EditorApi.Arg("node", node));

    public static void Set(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.Invoke(RouteIds.EDITOR_SESSION_SELECTION_SET, EditorApi.Arg("nodes", nodes));

    public static void Clear() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_SELECTION_CLEAR);
}
