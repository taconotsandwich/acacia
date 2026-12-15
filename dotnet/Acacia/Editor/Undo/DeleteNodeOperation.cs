using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record DeleteNodeOperation(
    string Label,
    NodeRef Node,
    NodeDeleteOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteNode;
}
