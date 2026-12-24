using Acacia.Engine;

namespace Acacia.Editor.Undo;

/// <summary>
/// Deletes an asset. <paramref name="PreviousBytes"/> are the bytes its file held before the edit:
/// <see cref="EditorUndo.Record"/> requires them, to put the file back on undo, and refuses bytes that
/// are not the source the editor imported. <see cref="EditorUndo.Execute"/> does not read them.
/// </summary>
public sealed record DeleteAssetOperation(
    string Label,
    AssetId Asset,
    string Path,
    ReadOnlyMemory<byte>? PreviousBytes = null
) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteAsset;
}
