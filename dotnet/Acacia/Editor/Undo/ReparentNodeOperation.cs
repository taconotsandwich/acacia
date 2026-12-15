using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record ReparentNodeOperation(
    string Label,
    NodeRef Node,
    NodeRef? PreviousParent,
    NodeRef? NewParent,
    ReparentOptions Options
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReparentNode;
}
