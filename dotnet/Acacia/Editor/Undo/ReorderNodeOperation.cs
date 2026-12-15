using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record ReorderNodeOperation(
    string Label,
    NodeRef Node,
    int PreviousSiblingIndex,
    int NewSiblingIndex) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReorderNode;
}
