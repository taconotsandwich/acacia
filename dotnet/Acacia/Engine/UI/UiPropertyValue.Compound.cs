using System.Buffers.Binary;
using System.Text;

namespace Acacia.Engine.UI;

public readonly partial struct UiPropertyValue
{
    private delegate void RecordWriter<T>(T value, Span<byte> destination);

    public static UiPropertyValue Angle(float radians) => Scalar(UiPropertyValueKind.Angle, radians);
    public static UiPropertyValue Duration(float seconds) => Scalar(UiPropertyValueKind.Duration, seconds);

    private static UiPropertyValue Scalar(UiPropertyValueKind kind, float value)
    {
        byte[] payload = new byte[4];
        UiStyleWire.Float(payload, value);
        return new(kind, payload);
    }

    public static UiPropertyValue Tracks(ReadOnlySpan<UiTrack> tracks) =>
        List(UiPropertyValueKind.TrackList, tracks, 32, static (value, bytes) => value.WriteTo(bytes));

    public static UiPropertyValue Transforms(ReadOnlySpan<UiTransformOp> operations) =>
        List(UiPropertyValueKind.TransformList, operations, UiAbi.UiTransformOp.Size, static (value, bytes) => value.WriteTo(bytes));

    public static UiPropertyValue Filters(ReadOnlySpan<UiFilterItem> items) =>
        List(UiPropertyValueKind.FilterList, items, UiAbi.UiFilterItem.Size, static (value, bytes) => value.WriteTo(bytes));

    public static UiPropertyValue Shadows(ReadOnlySpan<UiShadow> shadows) =>
        List(UiPropertyValueKind.ShadowList, shadows, 52, static (value, bytes) => value.WriteTo(bytes));

    public static UiPropertyValue TimingFunctions(ReadOnlySpan<Ease> functions) =>
        List(UiPropertyValueKind.TimingFunctionList, functions, UiAbi.UiEase.Size,
            static (value, bytes) => value.WriteUiWire(bytes));

    public static UiPropertyValue Properties(ReadOnlySpan<UiPropertyId> properties) =>
        List(UiPropertyValueKind.PropertyIdList, properties, 4, static (value, bytes) =>
        {
            EnumGuards.ThrowIfUndefined(value, nameof(properties));
            UiStyleWire.UInt(bytes, (uint)value);
        });

    public static UiPropertyValue AnimationNames(ReadOnlySpan<string?> names)
    {
        CheckCount(names.Length);
        byte[][] encoded = new byte[names.Length][];
        int size = checked(names.Length * 8);
        for (int i = 0; i < names.Length; i++)
        {
            encoded[i] = Encoding.UTF8.GetBytes(names[i] ?? string.Empty);
            size = checked(size + encoded[i].Length);
        }
        byte[] arena = new byte[size];
        int offset = names.Length * 8;
        for (int i = 0; i < names.Length; i++)
        {
            if (encoded[i].Length == 0)
                continue;
            Reference(arena.AsSpan(i * 8), offset, encoded[i].Length);
            encoded[i].CopyTo(arena.AsSpan(offset));
            offset += encoded[i].Length;
        }
        byte[] payload = new byte[8];
        Reference(payload, 0, names.Length);
        return new(UiPropertyValueKind.AnimationNameList, payload, arena);
    }

    public static UiPropertyValue Key(UiCollectionKey key)
    {
        byte[] text = KeyText(key);
        byte[] payload = new byte[UiAbi.UiCollectionKey.Size];
        WriteKey(payload, key, 0, text.Length);
        return new(UiPropertyValueKind.CollectionKey, payload, text);
    }

    public static UiPropertyValue Keys(IReadOnlyList<UiCollectionKey> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        CheckCount(keys.Count);
        const int record = UiAbi.UiCollectionKey.Size;
        byte[][] texts = new byte[keys.Count][];
        int size = checked(keys.Count * record);
        for (int i = 0; i < keys.Count; i++)
        {
            texts[i] = KeyText(keys[i]);
            size = checked(size + texts[i].Length);
        }
        // The records come first and the text they name after, as in every
        // value that points at text through its records.
        byte[] arena = new byte[size];
        int offset = keys.Count * record;
        for (int i = 0; i < keys.Count; i++)
        {
            WriteKey(arena.AsSpan(i * record, record), keys[i], offset, texts[i].Length);
            texts[i].CopyTo(arena.AsSpan(offset));
            offset += texts[i].Length;
        }
        byte[] payload = new byte[UiAbi.UiSliceRef.Size];
        Reference(payload, 0, keys.Count);
        return new(UiPropertyValueKind.CollectionKeyList, payload, arena);
    }

    public static UiPropertyValue Range(UiTextRange range)
    {
        byte[] @class = Encoding.UTF8.GetBytes(range.Class ?? throw new ArgumentNullException(nameof(range)));
        byte[] payload = new byte[UiAbi.UiRange.Size];
        UiStyleWire.UInt(payload.AsSpan(UiAbi.UiRange.start), range.Start);
        UiStyleWire.UInt(payload.AsSpan(UiAbi.UiRange.end), range.End);
        Reference(payload.AsSpan(UiAbi.UiRange.@class), 0, @class.Length);
        return new(UiPropertyValueKind.Range, payload, @class);
    }

    public static UiPropertyValue Ranges(IReadOnlyList<UiTextRange> ranges)
    {
        ArgumentNullException.ThrowIfNull(ranges);
        CheckCount(ranges.Count);
        const int record = UiAbi.UiRange.Size;
        byte[][] classes = new byte[ranges.Count][];
        int size = checked(ranges.Count * record);
        for (int i = 0; i < ranges.Count; i++)
        {
            classes[i] = Encoding.UTF8.GetBytes(ranges[i].Class ?? throw new ArgumentNullException(nameof(ranges)));
            size = checked(size + classes[i].Length);
        }
        byte[] arena = new byte[size];
        int offset = ranges.Count * record;
        for (int i = 0; i < ranges.Count; i++)
        {
            Span<byte> bytes = arena.AsSpan(i * record, record);
            UiStyleWire.UInt(bytes[UiAbi.UiRange.start..], ranges[i].Start);
            UiStyleWire.UInt(bytes[UiAbi.UiRange.end..], ranges[i].End);
            Reference(bytes[UiAbi.UiRange.@class..], offset, classes[i].Length);
            classes[i].CopyTo(arena.AsSpan(offset));
            offset += classes[i].Length;
        }
        byte[] payload = new byte[UiAbi.UiSliceRef.Size];
        Reference(payload, 0, ranges.Count);
        return new(UiPropertyValueKind.RangeList, payload, arena);
    }

    private static byte[] KeyText(UiCollectionKey key) => key.Kind switch
    {
        UiCollectionKeyKind.Integer => [],
        UiCollectionKeyKind.Text => Encoding.UTF8.GetBytes(key.Text ?? throw new ArgumentNullException(nameof(key))),
        _ => throw new ArgumentOutOfRangeException(nameof(key)),
    };

    private static void WriteKey(Span<byte> record, UiCollectionKey key, int textOffset, int textLength)
    {
        UiStyleWire.UInt(record, (uint)key.Kind);
        if (key.Kind == UiCollectionKeyKind.Integer)
            BinaryPrimitives.WriteInt64LittleEndian(record[UiAbi.UiCollectionKey.integer..], key.Integer);
        Reference(record[UiAbi.UiCollectionKey.text..], textOffset, textLength);
    }

    private static UiPropertyValue List<T>(UiPropertyValueKind kind, ReadOnlySpan<T> values,
        int recordSize, RecordWriter<T> write)
    {
        byte[] arena = EncodeList(values, recordSize, write);
        byte[] payload = new byte[8];
        Reference(payload, 0, values.Length);
        return new(kind, payload, arena);
    }

    private static byte[] EncodeList<T>(ReadOnlySpan<T> values, int recordSize, RecordWriter<T> write)
    {
        CheckCount(values.Length);
        byte[] arena = new byte[checked(values.Length * recordSize)];
        for (int i = 0; i < values.Length; i++)
            write(values[i], arena.AsSpan(i * recordSize, recordSize));
        return arena;
    }

    private static void CheckCount(int count)
    {
        if (count > UiStyleWire.MaxListCount)
            throw new ArgumentOutOfRangeException(nameof(count), "Style list exceeds the ABI limit.");
    }

    private static void Reference(Span<byte> bytes, int offset, int count)
    {
        UiStyleWire.UInt(bytes, count == 0 ? 0 : checked((uint)offset));
        UiStyleWire.UInt(bytes[4..], checked((uint)count));
    }
}
