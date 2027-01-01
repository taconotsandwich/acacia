using Acacia.Engine;

namespace Acacia.Editor.World;

/// <summary>World-node authoring facade. Persistent mutations are undoable editor operations.</summary>
public static class WorldNodes
{
    public static WorldDocument? CurrentDocument => WorldDocument.Current;

    public static IReadOnlyList<WorldNodeInfo> GetRootNodes() =>
        EditorApi.Invoke<IReadOnlyList<WorldNodeInfo>>(RouteIds.EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES);

    public static IReadOnlyList<WorldNodeInfo> GetChildren(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<WorldNodeInfo>>(
            RouteIds.EDITOR_SESSION_WORLD_NODES_GET_CHILDREN,
            EditorApi.Arg("node", node)
        );

    public static WorldNodeInfo GetNode(NodeRef node) =>
        EditorApi.Invoke<WorldNodeInfo>(RouteIds.EDITOR_SESSION_WORLD_NODES_GET_NODE, EditorApi.Arg("node", node));

    /// <summary>
    /// Read a node and its subtree as authored, with where it sits among its siblings, and change nothing.
    /// Capture before a delete, a reparent or a component removal, and give the result to the operation
    /// that records the edit. A node that an instance expands is not authored in the world: its capture
    /// holds the root of that instance, with the instance's overrides. It serves a component removal on
    /// that node, and no delete or reparent.
    /// </summary>
    public static NodeSnapshot Capture(NodeRef node) =>
        EditorApi.Invoke<NodeSnapshot>(RouteIds.EDITOR_SESSION_WORLD_NODES_CAPTURE, EditorApi.Arg("node", node));

    public static NodeRef CreateNode(NodeCreateOptions options) =>
        EditorApi.Invoke<NodeRef>(RouteIds.EDITOR_SESSION_WORLD_NODES_CREATE_NODE, EditorApi.Arg("options", options));

    public static void Delete(NodeRef node, NodeDeleteOptions options = default) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_DELETE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("options", options)
        );

    public static NodeRef Duplicate(NodeRef node) =>
        EditorApi.Invoke<NodeRef>(RouteIds.EDITOR_SESSION_WORLD_NODES_DUPLICATE, EditorApi.Arg("node", node));

    /// <summary>
    /// Rename exactly <paramref name="node"/> as one undo step, leaving the selection alone. An id that names
    /// no node in the open world is refused with an <see cref="EditorHostException"/>.
    /// </summary>
    public static void Rename(NodeRef node, string name) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_RENAME,
            EditorApi.Arg("node", node),
            EditorApi.Arg("name", name)
        );

    /// <summary>
    /// Move <paramref name="node"/> under <paramref name="newParent"/>, or to the top level when it is null.
    /// Its world pose stays, unless <paramref name="options"/> keep the local pose.
    /// </summary>
    public static void Reparent(NodeRef node, NodeRef? newParent, ReparentOptions options) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_REPARENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("newParent", newParent),
            EditorApi.Arg("options", options)
        );

    public static void Reorder(NodeRef node, int siblingIndex) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_REORDER,
            EditorApi.Arg("node", node),
            EditorApi.Arg("siblingIndex", siblingIndex)
        );

    public static void SetEnabled(NodeRef node, bool enabled) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_SET_ENABLED,
            EditorApi.Arg("node", node),
            EditorApi.Arg("enabled", enabled)
        );

    /// <summary>Get a 2D node's pose.</summary>
    public static NodePose2D GetPose2D(NodeRef node) =>
        EditorApi.Invoke<NodePose2D>(RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM2D, EditorApi.Arg("node", node));

    /// <summary>Set a 2D node's pose.</summary>
    public static void SetPose2D(NodeRef node, NodePose2D pose) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM2D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("transform", pose)
        );

    /// <summary>Get a 3D node's pose.</summary>
    public static NodePose3D GetPose3D(NodeRef node) =>
        EditorApi.Invoke<NodePose3D>(RouteIds.EDITOR_SESSION_WORLD_NODES_GET_TRANSFORM3D, EditorApi.Arg("node", node));

    /// <summary>Set a 3D node's pose.</summary>
    public static void SetPose3D(NodeRef node, NodePose3D pose) =>
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_WORLD_NODES_SET_TRANSFORM3D,
            EditorApi.Arg("node", node),
            EditorApi.Arg("transform", pose)
        );

    public static NodeRef? FindByName(string name) =>
        EditorApi.Invoke<NodeRef?>(RouteIds.EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME, EditorApi.Arg("name", name));

    /// <summary>
    /// Returns every node in the open world whose name equals <paramref name="name"/>, in hierarchy order.
    /// </summary>
    public static IReadOnlyList<NodeRef> FindAllByName(string name) =>
        EditorApi.Invoke<IReadOnlyList<NodeRef>>(
            RouteIds.EDITOR_SESSION_WORLD_NODES_FIND_ALL_BY_NAME,
            EditorApi.Arg("name", name)
        );
}
