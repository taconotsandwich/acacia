using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record CreateNodeOperation(
    string Label,
    NodeCreateOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateNode;
}
