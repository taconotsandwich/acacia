using Acacia.Editor.Assets;

namespace Acacia.Editor.Undo;

public sealed record ImportAssetOperation(string Label, string SourcePath, AssetImportOptions Options)
    : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ImportAsset;
}
