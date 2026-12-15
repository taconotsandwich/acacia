using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public sealed record CustomEditorOperation(
    string Label,
    string ApplyCommandId,
    string RevertCommandId,
    IReadOnlyDictionary<string, string> Arguments
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.Custom;
}
