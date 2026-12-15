namespace Acacia.Engine.UI;
public sealed partial class UiPresentation
{
    public bool TryFocusCollectionItem(UiElementId view, UiCollectionKey key, string localId, out UiElementId element)
    {
        ArgumentNullException.ThrowIfNull(localId);
        var answer = Call(UiAbi.UiPresentationCommand.TryFocusCollectionItem, UiAbi.UiCommandCollectionFocus.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandCollectionFocus.element, view);
            b.Key(a, UiAbi.UiCommandCollectionFocus.key, key);
            b.Text(a, UiAbi.UiCommandCollectionFocus.local_id, localId);
        });
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }
    public bool TryGetCollectionCount(UiCollectionId collection, out long count)
    {
        var document = Document;
        var answer = Call(UiAbi.UiPresentationCommand.TryGetCollectionCount, UiAbi.UiCommandCollection.Size, (_, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandCollection.document_instance, document.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollection.collection, collection.Value);
        });
        count = answer.Value is UiValue.Integer value ? value.Value : 0;
        return answer.Success;
    }
    public bool ReplaceCollection(UiCollectionId collection, IReadOnlyList<UiCollectionRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var document = Document;
        return Call(UiAbi.UiPresentationCommand.ReplaceCollection, UiAbi.UiCommandCollectionRecords.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandCollectionRecords.document_instance, document.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.collection, collection.Value);
            byte[] values = new byte[checked(records.Count * UiAbi.UiCollectionRecord.Size)];
            for (int i = 0; i < records.Count; i++) b.Record(values, i * UiAbi.UiCollectionRecord.Size, records[i]);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records, b.Push(values, UiAbi.UiCollectionRecord.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionRecords.records + 4, (uint)records.Count);
        }).Success;
    }
    public bool ApplyCollectionDiff(UiCollectionId collection, IReadOnlyList<UiCollectionChange> changes)
    {
        ArgumentNullException.ThrowIfNull(changes);
        var document = Document;
        return Call(UiAbi.UiPresentationCommand.ApplyCollectionDiff, UiAbi.UiCommandCollectionChanges.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandCollectionChanges.document_instance, document.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionChanges.collection, collection.Value);
            byte[] values = new byte[checked(changes.Count * UiAbi.UiCollectionChange.Size)];
            for (int i = 0; i < changes.Count; i++) b.Change(values, i * UiAbi.UiCollectionChange.Size, changes[i]);
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionChanges.changes, b.Push(values, UiAbi.UiCollectionChange.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandCollectionChanges.changes + 4, (uint)changes.Count);
        }).Success;
    }
}
