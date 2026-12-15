using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record SetTransformOperation3D(
    string Label,
    NodeRef Node,
    NodePose3D PreviousValue,
    NodePose3D NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform3D;
}
