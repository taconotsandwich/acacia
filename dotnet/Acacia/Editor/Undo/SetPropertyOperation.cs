using Acacia.Editor.Inspection;
using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

public sealed record SetPropertyOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType,
    PropertyPath Path,
    PropertyValue PreviousValue,
    PropertyValue NewValue
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetProperty;
}
