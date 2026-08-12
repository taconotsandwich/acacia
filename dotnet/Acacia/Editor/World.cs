using Acacia.Engine;

namespace Acacia.Editor.World;

public readonly record struct NodeRef(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static NodeRef Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

public enum ReparentMode
{
    KeepWorldTransform,
    KeepLocalTransform,
}

/// <summary>
/// Options for creating a world node. Leave <paramref name="Parent"/> unset (its
/// <see langword="null"/> default, serialized as wire null) to create at the top
/// level of the open node file; set it to nest the new node under that parent.
/// Placement is deterministic and never depends on the current editor selection.
/// <paramref name="Dimension"/> is required and pins the new node's kind. A
/// general node has no transform of any kind, so combining
/// <see cref="NodeDimension.General"/> with <paramref name="Transform"/> is an
/// error.
/// </summary>
public sealed record NodeCreateOptions(
    string Name,
    NodeDimension Dimension,
    NodeRef? Parent = null,
    EditorTransform3D? Transform = null);

public readonly record struct NodeDeleteOptions(bool KeepChildren);

public readonly record struct ReparentOptions(ReparentMode Mode, int? SiblingIndex = null);

public sealed record WorldNodeInfo(
    NodeRef Node,
    string Name,
    NodeRef? Parent,
    int SiblingIndex,
    bool IsActive,
    IReadOnlyList<NodeRef> Children);

public sealed record NodeViewportState(
    bool VisibleInViewport = true,
    bool Pickable = true,
    bool Locked = false);

public sealed record SelectionChangedEvent(
    IReadOnlyList<NodeRef> Previous,
    IReadOnlyList<NodeRef> Current);

public readonly record struct WorldDocumentId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static WorldDocumentId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

/// <summary>Open world document in the editor.</summary>
public sealed class WorldDocument
{
    public WorldDocument(WorldDocumentId id)
    {
        Id = id;
    }

    public WorldDocumentId Id { get; }

    public static WorldDocument? Current => EditorApi.Invoke<WorldDocument?>(EditorRoutes.WORLD_WORLD_DOCUMENT_CURRENT);

    public string Path => EditorApi.Invoke<string>(EditorRoutes.WORLD_WORLD_DOCUMENT_PATH, EditorApi.Arg("id", Id));

    public string Name => EditorApi.Invoke<string>(EditorRoutes.WORLD_WORLD_DOCUMENT_NAME, EditorApi.Arg("id", Id));

    public bool IsDirty => EditorApi.Invoke<bool>(EditorRoutes.WORLD_WORLD_DOCUMENT_IS_DIRTY, EditorApi.Arg("id", Id));

    public IReadOnlyList<NodeRef> Roots =>
        EditorApi.Invoke<IReadOnlyList<NodeRef>>(EditorRoutes.WORLD_WORLD_DOCUMENT_ROOTS, EditorApi.Arg("id", Id));

    public static WorldDocument Open(string path) =>
        EditorApi.Invoke<WorldDocument>(EditorRoutes.WORLD_WORLD_DOCUMENT_OPEN, EditorApi.Arg("path", path));

    public void Save() => EditorApi.Invoke(EditorRoutes.WORLD_WORLD_DOCUMENT_SAVE, EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_DOCUMENT_SAVE_AS,
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path));

    public void Close() => EditorApi.Invoke(EditorRoutes.WORLD_WORLD_DOCUMENT_CLOSE, EditorApi.Arg("id", Id));
}

/// <summary>Global world-node selection facade.</summary>
public static class Selection
{
    public static event Action<SelectionChangedEvent>? Changed;

    public static IReadOnlyList<NodeRef> Nodes => EditorApi.Invoke<IReadOnlyList<NodeRef>>(EditorRoutes.WORLD_SELECTION_NODES);

    public static NodeRef? Active => EditorApi.Invoke<NodeRef?>(EditorRoutes.WORLD_SELECTION_ACTIVE);

    public static void Set(NodeRef node) =>
        EditorApi.Invoke(EditorRoutes.WORLD_SELECTION_SET, EditorApi.Arg("node", node));

    public static void Set(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.Invoke(EditorRoutes.WORLD_SELECTION_SET, EditorApi.Arg("nodes", nodes));

    public static void Clear() => EditorApi.Invoke(EditorRoutes.WORLD_SELECTION_CLEAR);

    internal static void RaiseChanged(SelectionChangedEvent changed) => Changed?.Invoke(changed);
}

/// <summary>World-node authoring facade. Persistent mutations are undoable editor operations.</summary>
public static class WorldNodes
{
    public static WorldDocument? CurrentDocument => WorldDocument.Current;

    public static IReadOnlyList<WorldNodeInfo> GetRootNodes() =>
        EditorApi.Invoke<IReadOnlyList<WorldNodeInfo>>(EditorRoutes.WORLD_WORLD_NODES_GET_ROOT_NODES);

    public static IReadOnlyList<WorldNodeInfo> GetChildren(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<WorldNodeInfo>>(EditorRoutes.WORLD_WORLD_NODES_GET_CHILDREN, EditorApi.Arg("node", node));

    public static WorldNodeInfo GetNode(NodeRef node) =>
        EditorApi.Invoke<WorldNodeInfo>(EditorRoutes.WORLD_WORLD_NODES_GET_NODE, EditorApi.Arg("node", node));

    public static NodeRef CreateNode(NodeCreateOptions options) =>
        EditorApi.Invoke<NodeRef>(EditorRoutes.WORLD_WORLD_NODES_CREATE_NODE, EditorApi.Arg("options", options));

    public static void Delete(NodeRef node, NodeDeleteOptions options = default) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_DELETE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("options", options));

    public static NodeRef Duplicate(NodeRef node) =>
        EditorApi.Invoke<NodeRef>(EditorRoutes.WORLD_WORLD_NODES_DUPLICATE, EditorApi.Arg("node", node));

    public static void Rename(NodeRef node, string name) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_RENAME,
            EditorApi.Arg("node", node),
            EditorApi.Arg("name", name));

    public static void Reparent(NodeRef node, NodeRef? newParent, ReparentOptions options) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_REPARENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("newParent", newParent),
            EditorApi.Arg("options", options));

    public static void Reorder(NodeRef node, int siblingIndex) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_REORDER,
            EditorApi.Arg("node", node),
            EditorApi.Arg("siblingIndex", siblingIndex));

    public static void SetEnabled(NodeRef node, bool enabled) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_SET_ENABLED,
            EditorApi.Arg("node", node),
            EditorApi.Arg("enabled", enabled));

    public static NodeViewportState GetViewportState(NodeRef node) =>
        EditorApi.Invoke<NodeViewportState>(EditorRoutes.WORLD_WORLD_NODES_GET_VIEWPORT_STATE, EditorApi.Arg("node", node));

    public static void SetViewportState(NodeRef node, NodeViewportState state) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_SET_VIEWPORT_STATE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("state", state));

    /// <summary>Get a 2D node's planar transform.</summary>
    public static EditorTransform2D GetTransform2D(NodeRef node) =>
        EditorApi.Invoke<EditorTransform2D>(EditorRoutes.WORLD_WORLD_NODES_GET_TRANSFORM2_D, EditorApi.Arg("node", node));

    /// <summary>Set a 2D node's planar transform.</summary>
    public static void SetTransform2D(NodeRef node, EditorTransform2D transform) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_SET_TRANSFORM2_D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("transform", transform));

    /// <summary>Get a 3D node's transform.</summary>
    public static EditorTransform3D GetTransform3D(NodeRef node) =>
        EditorApi.Invoke<EditorTransform3D>(EditorRoutes.WORLD_WORLD_NODES_GET_TRANSFORM3_D, EditorApi.Arg("node", node));

    /// <summary>Set a 3D node's transform.</summary>
    public static void SetTransform3D(NodeRef node, EditorTransform3D transform) =>
        EditorApi.Invoke(
            EditorRoutes.WORLD_WORLD_NODES_SET_TRANSFORM3_D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("transform", transform));

    public static NodeRef? FindByName(string name) =>
        EditorApi.Invoke<NodeRef?>(EditorRoutes.WORLD_WORLD_NODES_FIND_BY_NAME, EditorApi.Arg("name", name));
}

/// <summary>Reusable node assets.</summary>
public static class NodeAssets
{
    /// <summary>
    /// Instantiate a node asset as a new world node. Leave <paramref name="parent"/>
    /// unset (its <see langword="null"/> default, serialized as wire null) to
    /// create at the top level of the open node file; pass a node to create the
    /// instance under it. Placement is deterministic and never depends on the
    /// current editor selection.
    /// </summary>
    public static NodeRef Instantiate(string nodeAssetPath, NodeRef? parent = null) =>
        EditorApi.Invoke<NodeRef>(
            EditorRoutes.WORLD_NODE_ASSETS_INSTANTIATE,
            EditorApi.Arg("nodeAssetPath", nodeAssetPath),
            EditorApi.Arg("parent", parent));
}
