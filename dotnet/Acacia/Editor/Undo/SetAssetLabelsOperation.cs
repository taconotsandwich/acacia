using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record SetAssetLabelsOperation(
    string Label,
    AssetId Asset,
    IReadOnlyList<string> PreviousLabels,
    IReadOnlyList<string> NewLabels
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetAssetLabels;
}
