namespace Acacia.Engine.UI;

public sealed partial class UIPresentation
{
    public bool TryFocusCollectionItem(UIElementId view, UICollectionKey key, string localId, out UIElementId element)
    {
        ArgumentNullException.ThrowIfNull(localId);
        var answer = Call(
            UIAbi.UIPresentationCommand.TryFocusCollectionItem,
            UIAbi.UICommandCollectionFocus.Size,
            (b, a) =>
            {
                UIMessageBuilder.Element(a, UIAbi.UICommandCollectionFocus.element, view);
                b.Key(a, UIAbi.UICommandCollectionFocus.key, key);
                b.Text(a, UIAbi.UICommandCollectionFocus.local_id, localId);
            }
        );
        element = answer.Element.GetValueOrDefault();
        return answer.Success;
    }

    public bool TryGetCollectionCount(UICollectionId collection, out long count)
    {
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryGetCollectionCount, UIAbi.UICommandCollection.Size, (_, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollection.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollection.collection, collection.Value);
        });
        count = answer.Value is UIValue.Integer value ? value.Value : 0;
        return answer.Success;
    }

    public bool ReplaceCollection(UICollectionId collection, IReadOnlyList<UICollectionRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ReplaceCollection, UIAbi.UICommandCollectionRecords.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollectionRecords.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.collection, collection.Value);
            byte[] values = new byte[checked(records.Count * UIAbi.UICollectionRecord.Size)];
            for (int i = 0; i < records.Count; i++)
                b.Record(values, i * UIAbi.UICollectionRecord.Size, records[i]);
            UIMessageBuilder.U32(
                a,
                UIAbi.UICommandCollectionRecords.records,
                b.Push(values, UIAbi.UICollectionRecord.Align)
            );
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionRecords.records + 4, (uint)records.Count);
        }).Success;
    }

    public bool ApplyCollectionDiff(UICollectionId collection, IReadOnlyList<UICollectionChange> changes)
    {
        ArgumentNullException.ThrowIfNull(changes);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ApplyCollectionDiff, UIAbi.UICommandCollectionChanges.Size, (b, a) =>
        {
            UIMessageBuilder.U64(a, UIAbi.UICommandCollectionChanges.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionChanges.collection, collection.Value);
            byte[] values = new byte[checked(changes.Count * UIAbi.UICollectionChange.Size)];
            for (int i = 0; i < changes.Count; i++)
                b.Change(values, i * UIAbi.UICollectionChange.Size, changes[i]);
            UIMessageBuilder.U32(
                a,
                UIAbi.UICommandCollectionChanges.changes,
                b.Push(values, UIAbi.UICollectionChange.Align)
            );
            UIMessageBuilder.U32(a, UIAbi.UICommandCollectionChanges.changes + 4, (uint)changes.Count);
        }).Success;
    }
}
