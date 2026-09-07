using System.Buffers;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

/// <summary>
/// The keyed collections a mounted document projects through its compiled item
/// templates, addressed by the authored collection name.
///
/// A collection is a list of keyed records, and a record's key is what its
/// mounted copy is kept against: a record that survives a write keeps the
/// instance it already had, whatever position it moved to. Every write is one
/// transaction checked whole before any of it is stored, so a refused write
/// leaves the collection and the document exactly as they were, and no
/// accepted-but-unrendered interval exists.
/// </summary>
public sealed partial class UiPresentation
{
    private const string ReadCollectionFailed = "Failed to read UI collection";
    private const string ReplaceCollectionFailed = "Failed to replace UI collection";
    private const string ApplyCollectionDiffFailed = "Failed to apply UI collection diff";

    /// <summary>
    /// Read how many records one collection holds. A document that projects no
    /// such collection answers <c>false</c>.
    /// </summary>
    public unsafe bool TryGetCollectionCount(string collection, out int count)
    {
        byte[] nameBytes = EncodeRequired(collection, nameof(collection));
        EntityGuards.EnsureAlive(_canvas.Inner);
        count = 0;
        int held = 0;
        fixed (byte* namePtr = nameBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_collection_count(
                _canvas.Inner,
                (nint)namePtr,
                nameBytes.Length,
                (nint)(&held));
            if (!HandleFacetStatus(status, ReadCollectionFailed))
                return false;
        }
        count = held;
        return true;
    }

    /// <summary>
    /// Replace everything one collection holds. The replacement is checked
    /// whole before any of it is stored, so a refused write answers
    /// <c>false</c> and changes nothing; an empty replacement empties the
    /// collection. A duplicate key, a field the collection does not declare, a
    /// value of the wrong kind, and a record missing a field its templates read
    /// are all refusals.
    /// </summary>
    public unsafe bool TryReplaceCollection(string collection, IReadOnlyList<UiCollectionRecord> records)
    {
        ArgumentNullException.ThrowIfNull(records);
        byte[] nameBytes = EncodeRequired(collection, nameof(collection));
        int count = records.Count;
        int fieldCount = 0;
        int total = 0;
        for (int i = 0; i < count; i++)
        {
            UiCollectionRecord record = records[i];
            ArgumentNullException.ThrowIfNull(record, nameof(records));
            RequireKey(record.Key, nameof(records));
            fieldCount += RequireFields(record.Fields, nameof(records));
            total += KeyLength(record.Key) + FieldsLength(record.Fields);
        }
        EntityGuards.EnsureAlive(_canvas.Inner);

        var keys = new FfiUiCollectionKey[count];
        var fields = new FfiUiCollectionField[fieldCount];
        byte[] blob = ArrayPool<byte>.Shared.Rent(Math.Max(total, 1));
        try
        {
            fixed (byte* bytes = blob)
            fixed (byte* namePtr = nameBytes)
            {
                int offset = 0;
                int at = 0;
                for (int i = 0; i < count; i++)
                {
                    keys[i] = DescribeKey(records[i].Key, blob, bytes, ref offset);
                    at = DescribeFields(fields, at, i, records[i].Fields, blob, bytes, ref offset);
                }
                fixed (FfiUiCollectionKey* firstKey = keys)
                fixed (FfiUiCollectionField* firstField = fields)
                {
                    StatusCode status = NativeMethods.acacia_ui_collection_replace(
                        _canvas.Inner,
                        (nint)namePtr,
                        nameBytes.Length,
                        (nint)firstKey,
                        count,
                        (nint)firstField,
                        fieldCount);
                    return HandleFacetStatus(status, ReplaceCollectionFailed);
                }
            }
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(blob);
        }
    }

    /// <summary>
    /// Apply an ordered diff as one transaction. The changes are folded in
    /// order onto what the collection holds and the result is checked whole, so
    /// a change naming a record the fold does not hold refuses the whole batch
    /// and changes nothing.
    /// </summary>
    public unsafe bool TryApplyCollectionDiff(string collection, IReadOnlyList<UiCollectionChange> changes)
    {
        ArgumentNullException.ThrowIfNull(changes);
        byte[] nameBytes = EncodeRequired(collection, nameof(collection));
        int count = changes.Count;
        int fieldCount = 0;
        int total = 0;
        for (int i = 0; i < count; i++)
        {
            UiCollectionChange change = changes[i];
            ArgumentNullException.ThrowIfNull(change, nameof(changes));
            if (change.Kind != UiCollectionDiffKind.Clear)
                RequireKey(change.Key, nameof(changes));
            if (change.After is { } after)
                RequireKey(after, nameof(changes));
            fieldCount += RequireFields(change.Fields, nameof(changes));
            total += KeyLength(change.Key) + FieldsLength(change.Fields);
            if (change.After is { } sibling)
                total += KeyLength(sibling);
        }
        EntityGuards.EnsureAlive(_canvas.Inner);

        var wire = new FfiUiCollectionChange[count];
        var fields = new FfiUiCollectionField[fieldCount];
        byte[] blob = ArrayPool<byte>.Shared.Rent(Math.Max(total, 1));
        try
        {
            fixed (byte* bytes = blob)
            fixed (byte* namePtr = nameBytes)
            {
                int offset = 0;
                int at = 0;
                for (int i = 0; i < count; i++)
                {
                    UiCollectionChange change = changes[i];
                    wire[i].Kind = (byte)change.Kind;
                    wire[i].Key = change.Kind == UiCollectionDiffKind.Clear
                        ? default
                        : DescribeKey(change.Key, blob, bytes, ref offset);
                    wire[i].After = change.After is { } sibling
                        ? DescribeKey(sibling, blob, bytes, ref offset)
                        : default;
                    at = DescribeFields(fields, at, i, change.Fields, blob, bytes, ref offset);
                }
                fixed (FfiUiCollectionChange* firstChange = wire)
                fixed (FfiUiCollectionField* firstField = fields)
                {
                    StatusCode status = NativeMethods.acacia_ui_collection_apply(
                        _canvas.Inner,
                        (nint)namePtr,
                        nameBytes.Length,
                        (nint)firstChange,
                        count,
                        (nint)firstField,
                        fieldCount);
                    return HandleFacetStatus(status, ApplyCollectionDiffFailed);
                }
            }
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(blob);
        }
    }

    /// <summary>
    /// Check that a key names a record at all. A kind this surface cannot spell
    /// is a call that should not have been made, not an answer the document
    /// gives.
    /// </summary>
    private static void RequireKey(UiCollectionKey key, string parameterName)
    {
        switch (key.Kind)
        {
            case UiCollectionKeyKind.Integer:
                return;
            case UiCollectionKeyKind.Text:
                ArgumentException.ThrowIfNullOrWhiteSpace(key.Text, parameterName);
                return;
            default:
                throw new ArgumentException(
                    $"A {key.Kind} collection key cannot name a record.",
                    parameterName);
        }
    }

    /// <summary>Check every field of one record or change, and count them.</summary>
    private static int RequireFields(IReadOnlyList<UiCollectionField> fields, string parameterName)
    {
        ArgumentNullException.ThrowIfNull(fields, parameterName);
        for (int i = 0; i < fields.Count; i++)
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(fields[i].Field, parameterName);
            RequireWritable(fields[i].Value, parameterName);
        }
        return fields.Count;
    }

    /// <summary>How many bytes a key occupies in the blob, which is none unless it is text.</summary>
    private static int KeyLength(UiCollectionKey key) =>
        key.Kind == UiCollectionKeyKind.Text ? Encoding.UTF8.GetByteCount(key.Text) : 0;

    /// <summary>How many bytes the names and texts of one field list occupy.</summary>
    private static int FieldsLength(IReadOnlyList<UiCollectionField> fields)
    {
        int total = 0;
        for (int i = 0; i < fields.Count; i++)
            total += Encoding.UTF8.GetByteCount(fields[i].Field) + TextLength(fields[i].Value);
        return total;
    }

    /// <summary>Spell one key as the record the runtime reads.</summary>
    private static unsafe FfiUiCollectionKey DescribeKey(
        UiCollectionKey key,
        byte[] blob,
        byte* bytes,
        ref int offset)
    {
        FfiUiCollectionKey record = default;
        if (key.Kind == UiCollectionKeyKind.Text)
        {
            int at = offset;
            int length = Encoding.UTF8.GetBytes(key.Text, blob.AsSpan(offset));
            offset += length;
            record.Kind = (byte)UiCollectionKeyEncoding.Text;
            record.TextPtr = (nint)(bytes + at);
            record.TextLen = length;
            return record;
        }
        record.Kind = (byte)UiCollectionKeyEncoding.Integer;
        record.Integer = key.Integer;
        return record;
    }

    /// <summary>
    /// Spell one field list as the records the runtime reads, each naming the
    /// record or change it belongs to, and answer where the next list starts.
    /// </summary>
    private static unsafe int DescribeFields(
        FfiUiCollectionField[] into,
        int at,
        int owner,
        IReadOnlyList<UiCollectionField> fields,
        byte[] blob,
        byte* bytes,
        ref int offset)
    {
        for (int i = 0; i < fields.Count; i++)
        {
            UiCollectionField field = fields[i];
            FfiUiCollectionField record = default;
            record.Record = owner;
            int nameAt = offset;
            int nameLength = Encoding.UTF8.GetBytes(field.Field, blob.AsSpan(offset));
            offset += nameLength;
            record.NamePtr = (nint)(bytes + nameAt);
            record.NameLen = nameLength;
            record.Kind = (byte)field.Value.Kind;
            switch (field.Value.Kind)
            {
                case UiBindingValueKind.Boolean:
                    record.Boolean = field.Value.Boolean ? (byte)1 : (byte)0;
                    break;
                case UiBindingValueKind.Integer:
                    record.Integer = field.Value.Integer;
                    break;
                case UiBindingValueKind.Number:
                    record.Number = field.Value.Number;
                    break;
                case UiBindingValueKind.Text:
                    int textAt = offset;
                    int textLength = Encoding.UTF8.GetBytes(field.Value.Text, blob.AsSpan(offset));
                    offset += textLength;
                    record.TextPtr = (nint)(bytes + textAt);
                    record.TextLen = textLength;
                    break;
                case UiBindingValueKind.Asset:
                    UuidConvert.ToBigEndian(field.Value.Asset.Value, record.Asset);
                    break;
            }
            into[at++] = record;
        }
        return at;
    }
}
