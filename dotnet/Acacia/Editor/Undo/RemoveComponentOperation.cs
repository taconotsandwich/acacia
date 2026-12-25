using Acacia.Editor.World;

namespace Acacia.Editor.Undo;

/// <summary>
/// Removes a component from a node. <paramref name="PreviousSnapshot"/> is the capture of the node from
/// before the edit: <see cref="EditorUndo.Record"/> requires it, and <see cref="EditorUndo.Execute"/> does
/// not read it.
/// </summary>
public sealed record RemoveComponentOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType,
    NodeSnapshot? PreviousSnapshot = null
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RemoveComponent;
}
