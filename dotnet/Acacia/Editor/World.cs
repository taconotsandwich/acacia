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
/// <paramref name="Dimension"/> pins the new node's kind; leave it
/// <see langword="null"/> to inherit the parent's kind (a top-level node defaults
/// to 3D). A <see cref="NodeDimension.General"/> node has no transform of any
/// kind, so combining it with <paramref name="Transform"/> is an error.
/// </summary>
public sealed record NodeCreateOptions(
    string Name,
    NodeRef? Parent = null,
    EditorTransform? Transform = null,
    NodeDimension? Dimension = null);

public readonly record struct NodeDeleteOptions(bool KeepChildren);

public readonly record struct ReparentOptions(ReparentMode Mode, int? SiblingIndex = null);

public sealed record WorldNodeInfo(
    NodeRef Node,
    string Name,
    NodeRef? Parent,
    int SiblingIndex,
    bool IsActive,
    IReadOnlyList<NodeRef> Children);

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

    public static WorldDocument? Current => EditorApi.NotReady<WorldDocument?>();

    public string Path => EditorApi.NotReady<string>(EditorApi.Arg("id", Id));

    public string Name => EditorApi.NotReady<string>(EditorApi.Arg("id", Id));

    public bool IsDirty => EditorApi.NotReady<bool>(EditorApi.Arg("id", Id));

    public IReadOnlyList<NodeRef> Roots =>
        EditorApi.NotReady<IReadOnlyList<NodeRef>>(EditorApi.Arg("id", Id));

    public static WorldDocument Open(string path) =>
        EditorApi.NotReady<WorldDocument>(EditorApi.Arg("path", path));

    public void Save() => EditorApi.NotReady(EditorApi.Arg("id", Id));

    public void SaveAs(string path) =>
        EditorApi.NotReady(
            EditorApi.Arg("id", Id),
            EditorApi.Arg("path", path));

    public void Close() => EditorApi.NotReady(EditorApi.Arg("id", Id));
}

/// <summary>Global world-node selection facade.</summary>
public static class Selection
{
    public static event Action<SelectionChangedEvent>? Changed;

    public static IReadOnlyList<NodeRef> Nodes => EditorApi.NotReady<IReadOnlyList<NodeRef>>();

    public static NodeRef? Active => EditorApi.NotReady<NodeRef?>();

    public static void Set(NodeRef node) =>
        EditorApi.NotReady(EditorApi.Arg("node", node));

    public static void Set(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.NotReady(EditorApi.Arg("nodes", nodes));

    public static void Clear() => EditorApi.NotReady();

    internal static void RaiseChanged(SelectionChangedEvent changed) => Changed?.Invoke(changed);
}

/// <summary>World-node authoring facade. Persistent mutations are undoable editor operations.</summary>
public static class WorldNodes
{
    public static WorldDocument? CurrentDocument => WorldDocument.Current;

    public static IReadOnlyList<WorldNodeInfo> GetRootNodes() =>
        EditorApi.NotReady<IReadOnlyList<WorldNodeInfo>>();

    public static IReadOnlyList<WorldNodeInfo> GetChildren(NodeRef node) =>
        EditorApi.NotReady<IReadOnlyList<WorldNodeInfo>>(EditorApi.Arg("node", node));

    public static WorldNodeInfo GetNode(NodeRef node) =>
        EditorApi.NotReady<WorldNodeInfo>(EditorApi.Arg("node", node));

    public static NodeRef CreateNode(NodeCreateOptions options) =>
        EditorApi.NotReady<NodeRef>(EditorApi.Arg("options", options));

    public static void Delete(NodeRef node, NodeDeleteOptions options = default) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("options", options));

    public static NodeRef Duplicate(NodeRef node) =>
        EditorApi.NotReady<NodeRef>(EditorApi.Arg("node", node));

    public static void Rename(NodeRef node, string name) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("name", name));

    public static void Reparent(NodeRef node, NodeRef? newParent, ReparentOptions options) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("newParent", newParent),
            EditorApi.Arg("options", options));

    public static void Reorder(NodeRef node, int siblingIndex) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("siblingIndex", siblingIndex));

    public static void SetEnabled(NodeRef node, bool enabled) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("enabled", enabled));

    /// <summary>Get a node's transform in 3D shape.</summary>
    /// <remarks>
    /// Dimension-aware. A 3D node returns its 3D transform. A 2D node returns the
    /// truthful 3D view of its 2D transform: position <c>[x, y, 0]</c>, rotation the
    /// Z-axis quaternion of the planar angle, scale <c>[sx, sy, 1]</c>. A general
    /// node has no transform of any kind and the call fails.
    /// </remarks>
    public static EditorTransform GetTransform(NodeRef node) =>
        EditorApi.NotReady<EditorTransform>(EditorApi.Arg("node", node));

    /// <summary>Set a node's transform from 3D shape.</summary>
    /// <remarks>
    /// Dimension-aware. A 3D node sets its 3D transform. A 2D node maps the input
    /// onto its 2D transform — x/y position, the Z-axis angle of the rotation, and
    /// x/y scale; the z position, x/y tilt, and z scale are dropped. A general node
    /// has no transform of any kind and the call fails, writing nothing.
    /// </remarks>
    public static void SetTransform(NodeRef node, EditorTransform transform) =>
        EditorApi.NotReady(
            EditorApi.Arg("node", node),
            EditorApi.Arg("transform", transform));

    public static NodeRef? FindByName(string name) =>
        EditorApi.NotReady<NodeRef?>(EditorApi.Arg("name", name));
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
        EditorApi.NotReady<NodeRef>(
            EditorApi.Arg("nodeAssetPath", nodeAssetPath),
            EditorApi.Arg("parent", parent));
}
