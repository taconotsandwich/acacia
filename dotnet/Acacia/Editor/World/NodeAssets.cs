namespace Acacia.Editor.World;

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
            RouteIds.EDITOR_SESSION_NODE_ASSETS_INSTANTIATE,
            EditorApi.Arg("nodeAssetPath", nodeAssetPath),
            EditorApi.Arg("parent", parent)
        );

    /// <summary>
    /// Save the subtree rooted at <paramref name="node"/> as a reusable node
    /// asset named <paramref name="name"/> under <c>assets/node-assets/</c>, as
    /// one undoable operation, and return the new asset's project-relative path.
    /// </summary>
    public static string CreateNodeAsset(NodeRef node, string name) =>
        EditorApi.Invoke<string>(
            RouteIds.EDITOR_SESSION_NODE_ASSETS_CREATE_NODE_ASSET,
            EditorApi.Arg("node", node),
            EditorApi.Arg("name", name)
        );
}
