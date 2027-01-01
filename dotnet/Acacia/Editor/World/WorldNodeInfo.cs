namespace Acacia.Editor.World;

public sealed record WorldNodeInfo(
    NodeRef Node,
    string Name,
    NodeRef? Parent,
    int SiblingIndex,
    bool IsEnabled,
    IReadOnlyList<NodeRef> Children
);
