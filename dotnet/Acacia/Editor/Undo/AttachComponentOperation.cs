using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record AttachComponentOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.AttachComponent;
}
