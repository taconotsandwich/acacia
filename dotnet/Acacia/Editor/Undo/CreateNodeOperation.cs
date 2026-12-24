using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

/// <summary>
/// Creates a node. <paramref name="Node"/> is the node the edit made: <see cref="EditorUndo.Record"/>
/// requires it, and <see cref="EditorUndo.Execute"/> does not read it.
/// </summary>
public sealed record CreateNodeOperation(string Label, NodeCreateOptions Options, NodeRef? Node = null)
    : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateNode;
}
