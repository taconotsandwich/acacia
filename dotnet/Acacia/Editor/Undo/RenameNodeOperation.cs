using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record RenameNodeOperation(
    string Label,
    NodeRef Node,
    string PreviousName,
    string NewName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RenameNode;
}
