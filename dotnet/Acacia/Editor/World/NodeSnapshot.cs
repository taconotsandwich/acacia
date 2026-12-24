namespace Acacia.Editor.World;

/// <summary>
/// What <see cref="WorldNodes.Capture"/> read of a world node: the node and its subtree as authored, and
/// where it sits among its siblings. An operation carries it as its previous snapshot, so that the undo of an
/// edit recorded with <see cref="Undo.EditorUndo.Record"/> puts that state back.
/// </summary>
public sealed class NodeSnapshot
{
    internal NodeSnapshot(EditorHostWireValue payload)
    {
        Payload = payload;
    }

    internal EditorHostWireValue Payload { get; }
}
