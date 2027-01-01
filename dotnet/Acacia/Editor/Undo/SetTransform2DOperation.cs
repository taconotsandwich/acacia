using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record SetTransform2DOperation(string Label, NodeRef Node, NodePose2D PreviousValue, NodePose2D NewValue)
    : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform2D;
}
