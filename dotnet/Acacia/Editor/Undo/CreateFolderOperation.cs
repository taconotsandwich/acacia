using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record CreateFolderOperation(
    string Label,
    string Parent,
    string Name) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateFolder;
}
