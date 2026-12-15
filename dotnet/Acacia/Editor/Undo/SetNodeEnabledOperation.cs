using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record SetNodeEnabledOperation(
    string Label,
    NodeRef Node,
    bool PreviousValue,
    bool NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetNodeEnabled;
}
