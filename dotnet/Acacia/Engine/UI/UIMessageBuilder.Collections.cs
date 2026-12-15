namespace Acacia.Engine.UI;

internal sealed partial class UIMessageBuilder
{
    private void Fields(Span<byte> target, int offset, IReadOnlyList<UICollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        byte[] values = new byte[checked(fields.Count * UIAbi.UICollectionFieldValue.Size)];
        for (int i = 0; i < fields.Count; i++)
        {
            int at = i * UIAbi.UICollectionFieldValue.Size;
            U32(values, at + UIAbi.UICollectionFieldValue.field, fields[i].Field.Value);
            Value(values, at + UIAbi.UICollectionFieldValue.value, fields[i].Value);
        }
        U32(target, offset, Push(values, UIAbi.UICollectionFieldValue.Align));
        U32(target, offset + 4, (uint)fields.Count);
    }

    internal void Record(Span<byte> target, int offset, UICollectionRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        Key(target, offset + UIAbi.UICollectionRecord.key, record.Key);
        OptionalKey(target, offset + UIAbi.UICollectionRecord.parent, record.Parent);
        Fields(target, offset + UIAbi.UICollectionRecord.fields, record.Fields);
    }

    internal void Change(Span<byte> target, int offset, UICollectionChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        U32(target, offset, (uint)change.Kind);
        offset += UIAbi.UICollectionChange.Payload;
        switch (change.Kind)
        {
            case UICollectionDiffKind.Insert:
                OptionalKey(target, offset + UIAbi.UICollectionInsert.after_key, change.After);
                Record(target, offset + UIAbi.UICollectionInsert.record, change.Record!);
                break;
            case UICollectionDiffKind.Update:
                Key(target, offset + UIAbi.UICollectionUpdate.key, change.Key);
                Fields(target, offset + UIAbi.UICollectionUpdate.fields, change.Fields);
                break;
            case UICollectionDiffKind.Move:
                Key(target, offset + UIAbi.UICollectionMove.key, change.Key);
                OptionalKey(target, offset + UIAbi.UICollectionMove.after_key, change.After);
                break;
            case UICollectionDiffKind.Remove:
                Key(target, offset, change.Key);
                break;
            case UICollectionDiffKind.Clear:
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(change));
        }
    }
}
