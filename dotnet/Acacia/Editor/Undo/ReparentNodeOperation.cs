using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

/// <summary>
/// Moves a node under another parent. <paramref name="PreviousSnapshot"/> is the capture of the node from
/// before the edit: <see cref="EditorUndo.Record"/> requires it, and refuses when its parent is not
/// <paramref name="PreviousParent"/>. <see cref="EditorUndo.Execute"/> does not read it.
/// </summary>
public sealed record ReparentNodeOperation(
    string Label,
    NodeRef Node,
    NodeRef? PreviousParent,
    NodeRef? NewParent,
    ReparentOptions Options,
    NodeSnapshot? PreviousSnapshot = null
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReparentNode;
}
