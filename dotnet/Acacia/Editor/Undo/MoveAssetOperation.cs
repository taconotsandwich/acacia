using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record MoveAssetOperation(
    string Label,
    AssetId Asset,
    string PreviousFolder,
    string NewFolder) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.MoveAsset;
}
