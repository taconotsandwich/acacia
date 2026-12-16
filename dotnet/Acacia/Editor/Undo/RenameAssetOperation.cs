using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record RenameAssetOperation(string Label, AssetId Asset, string PreviousName, string NewName)
    : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RenameAsset;
}
