namespace Acacia.Editor.World;

/// <summary>
/// Describes structural changes to the open world's node hierarchy.
/// <see cref="Modified"/> contains only nodes whose name, parent, sibling
/// order, or active flag changed; edits to components or scripts are not
/// included, while siblings whose order shifted when nodes were inserted or
/// moved are included. After a change of world, <see cref="Removed"/> holds
/// the previous world's nodes and <see cref="Added"/> holds the newly opened
/// world's nodes; a node can appear in both when the same world is reopened
/// or reverted.
/// </summary>
public sealed record HierarchyChangedEvent(
    IReadOnlyList<NodeRef> Added,
    IReadOnlyList<NodeRef> Removed,
    IReadOnlyList<NodeRef> Modified
);
