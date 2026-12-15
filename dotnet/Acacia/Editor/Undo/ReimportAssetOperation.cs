using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record ReimportAssetOperation(
    string Label,
    AssetId Asset) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReimportAsset;
}
