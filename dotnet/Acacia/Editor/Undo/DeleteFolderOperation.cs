namespace Acacia.Editor.Undo;

public sealed record DeleteFolderOperation(string Label, string Path) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteFolder;
}
