namespace Acacia.Engine.UI;
internal sealed partial class UiMessageBuilder
{
    private void Fields(Span<byte> target, int offset, IReadOnlyList<UiCollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        byte[] values = new byte[checked(fields.Count * UiAbi.UiCollectionFieldValue.Size)];
        for (int i = 0; i < fields.Count; i++) {
            int at = i * UiAbi.UiCollectionFieldValue.Size;
            U32(values, at + UiAbi.UiCollectionFieldValue.field, fields[i].Field.Value);
            Value(values, at + UiAbi.UiCollectionFieldValue.value, fields[i].Value);
        }
        U32(target, offset, Push(values, UiAbi.UiCollectionFieldValue.Align));
        U32(target, offset + 4, (uint)fields.Count);
    }
    internal void Record(Span<byte> target, int offset, UiCollectionRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        Key(target, offset + UiAbi.UiCollectionRecord.key, record.Key);
        OptionalKey(target, offset + UiAbi.UiCollectionRecord.parent, record.Parent);
        Fields(target, offset + UiAbi.UiCollectionRecord.fields, record.Fields);
    }
    internal void Change(Span<byte> target, int offset, UiCollectionChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        U32(target, offset, (uint)change.Kind);
        offset += UiAbi.UiCollectionChange.Payload;
        switch (change.Kind) {
            case UiCollectionDiffKind.Insert:
                OptionalKey(target, offset + UiAbi.UiCollectionInsert.after_key, change.After);
                Record(target, offset + UiAbi.UiCollectionInsert.record, change.Record!);
                break;
            case UiCollectionDiffKind.Update:
                Key(target, offset + UiAbi.UiCollectionUpdate.key, change.Key);
                Fields(target, offset + UiAbi.UiCollectionUpdate.fields, change.Fields);
                break;
            case UiCollectionDiffKind.Move:
                Key(target, offset + UiAbi.UiCollectionMove.key, change.Key);
                OptionalKey(target, offset + UiAbi.UiCollectionMove.after_key, change.After);
                break;
            case UiCollectionDiffKind.Remove: Key(target, offset, change.Key); break;
            case UiCollectionDiffKind.Clear: break;
            default: throw new ArgumentOutOfRangeException(nameof(change));
        }
    }
}
