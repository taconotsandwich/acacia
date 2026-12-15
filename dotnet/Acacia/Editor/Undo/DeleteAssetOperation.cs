using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record DeleteAssetOperation(
    string Label,
    AssetId Asset,
    string Path) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteAsset;
}
