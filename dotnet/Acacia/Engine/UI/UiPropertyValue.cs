using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// Internal wire carrier for typed control-property commands and readbacks.
/// </summary>
internal readonly struct UiPropertyValue
{
    internal const int ByteLength = 112;
    private const int PayloadOffset = 8;

    private readonly byte[]? _payload;
    private readonly byte[]? _arena;

    private UiPropertyValue(UiPropertyValueKind kind, ulong low, ulong high)
    {
        Kind = kind;
        _payload = new byte[16];
        BinaryPrimitives.WriteUInt64LittleEndian(_payload, low);
        BinaryPrimitives.WriteUInt64LittleEndian(_payload.AsSpan(8), high);
        _arena = null;
    }

    private UiPropertyValue(UiPropertyValueKind kind, byte[] payload, byte[]? arena = null)
    {
        Kind = kind;
        _payload = payload;
        _arena = arena;
    }

    internal static UiPropertyValue FromWire(UiPropertyValueKind kind, byte[] payload, byte[]? arena) =>
        new(kind, payload, arena);

    internal int ArenaByteLength => _arena?.Length ?? 0;
    internal ReadOnlySpan<byte> Arena => _arena;
    internal UiPropertyValueKind Kind { get; }

    internal void WriteArenaTo(Span<byte> destination) => Arena.CopyTo(destination);

    internal static UiPropertyValue Boolean(bool value) =>
        new(UiPropertyValueKind.Boolean, value ? 1u : 0u, 0);

    internal static UiPropertyValue Integer(long value) =>
        new(UiPropertyValueKind.Integer, unchecked((ulong)value), 0);

    internal static UiPropertyValue Number(double value)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "A control property number must be finite.");
        return new UiPropertyValue(UiPropertyValueKind.Number, BitConverter.DoubleToUInt64Bits(value), 0);
    }

    internal static UiPropertyValue Position(UiPosition2 position)
    {
        byte[] payload = new byte[UiAbi.UiPosition2.Size];
        position.WriteTo(payload);
        return new UiPropertyValue(UiPropertyValueKind.Position2, payload);
    }

    internal static UiPropertyValue AssetId(Guid asset)
    {
        byte[] payload = new byte[16];
        asset.TryWriteBytes(payload, bigEndian: true, out _);
        return new UiPropertyValue(UiPropertyValueKind.AssetId, payload);
    }

    internal static UiPropertyValue Text(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] arena = Encoding.UTF8.GetBytes(text);
        byte[] payload = new byte[8];
        BinaryPrimitives.WriteUInt32LittleEndian(payload.AsSpan(4), checked((uint)arena.Length));
        return new UiPropertyValue(UiPropertyValueKind.String, payload, arena);
    }

    internal static UiPropertyValue Key(UiCollectionKey key)
    {
        byte[] text = KeyText(key);
        byte[] payload = new byte[UiAbi.UiCollectionKey.Size];
        WriteKey(payload, key, 0, text.Length);
        return new(UiPropertyValueKind.CollectionKey, payload, text);
    }

    internal static UiPropertyValue Keys(IReadOnlyList<UiCollectionKey> keys)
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

    internal static UiPropertyValue Range(UiTextRange range)
    {
        byte[] @class = Encoding.UTF8.GetBytes(range.Class ?? throw new ArgumentNullException(nameof(range)));
        byte[] payload = new byte[UiAbi.UiRange.Size];
        UiStyleWire.UInt(payload.AsSpan(UiAbi.UiRange.start), range.Start);
        UiStyleWire.UInt(payload.AsSpan(UiAbi.UiRange.end), range.End);
        Reference(payload.AsSpan(UiAbi.UiRange.@class), 0, @class.Length);
        return new(UiPropertyValueKind.Range, payload, @class);
    }

    internal static UiPropertyValue Ranges(IReadOnlyList<UiTextRange> ranges)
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

    internal bool TryGetBoolean(out bool value)
    {
        bool held = Holds(UiPropertyValueKind.Boolean, out var payload);
        value = held && U32(payload, 0) != 0;
        return held;
    }

    internal bool TryGetInteger(out long value)
    {
        bool held = Holds(UiPropertyValueKind.Integer, out var payload);
        value = held ? BinaryPrimitives.ReadInt64LittleEndian(payload) : default;
        return held;
    }

    internal bool TryGetNumber(out double value)
    {
        bool held = Holds(UiPropertyValueKind.Number, out var payload);
        value = held ? BinaryPrimitives.ReadDoubleLittleEndian(payload) : default;
        return held;
    }

    internal bool TryGetAssetId(out Guid value)
    {
        bool held = Holds(UiPropertyValueKind.AssetId, out var payload);
        value = held ? new Guid(payload[..16], bigEndian: true) : default;
        return held;
    }

    internal bool TryGetText(out string value)
    {
        bool held = Holds(UiPropertyValueKind.String, out var payload);
        value = held ? ReadText(payload) : string.Empty;
        return held;
    }

    internal bool TryGetPosition(out UiPosition2 value)
    {
        bool held = Holds(UiPropertyValueKind.Position2, out var payload);
        value = held
            ? new UiPosition2(ReadLength(payload[UiAbi.UiPosition2.x..]), ReadLength(payload[UiAbi.UiPosition2.y..]))
            : default;
        return held;
    }

    internal bool TryGetKey(out UiCollectionKey value)
    {
        bool held = Holds(UiPropertyValueKind.CollectionKey, out var payload);
        value = held ? ReadKey(payload) : default;
        return held;
    }

    internal bool TryGetKeys(out ImmutableArray<UiCollectionKey> value)
    {
        value = [];
        if (!Holds(UiPropertyValueKind.CollectionKeyList, out var payload))
            return false;
        int count = (int)U32(payload, 4);
        ReadOnlySpan<byte> records = _arena.AsSpan((int)U32(payload, 0), count * UiAbi.UiCollectionKey.Size);
        var keys = ImmutableArray.CreateBuilder<UiCollectionKey>(count);
        for (int i = 0; i < count; i++)
            keys.Add(ReadKey(records.Slice(i * UiAbi.UiCollectionKey.Size, UiAbi.UiCollectionKey.Size)));
        value = keys.MoveToImmutable();
        return true;
    }

    internal bool TryGetRange(out UiTextRange value)
    {
        bool held = Holds(UiPropertyValueKind.Range, out var payload);
        value = held
            ? new UiTextRange(
                U32(payload, UiAbi.UiRange.start),
                U32(payload, UiAbi.UiRange.end),
                ReadText(payload[UiAbi.UiRange.@class..]))
            : default;
        return held;
    }

    internal bool TryGetRanges(out ImmutableArray<UiTextRange> value)
    {
        value = [];
        if (!Holds(UiPropertyValueKind.RangeList, out var payload))
            return false;
        int count = (int)U32(payload, 4);
        ReadOnlySpan<byte> records = _arena.AsSpan((int)U32(payload, 0), count * UiAbi.UiRange.Size);
        var ranges = ImmutableArray.CreateBuilder<UiTextRange>(count);
        for (int i = 0; i < count; i++)
        {
            ReadOnlySpan<byte> record = records.Slice(i * UiAbi.UiRange.Size, UiAbi.UiRange.Size);
            ranges.Add(new UiTextRange(
                U32(record, UiAbi.UiRange.start),
                U32(record, UiAbi.UiRange.end),
                ReadText(record[UiAbi.UiRange.@class..])));
        }
        value = ranges.MoveToImmutable();
        return true;
    }

    internal bool TryGetRect(out UiElementRect value)
    {
        bool held = Holds(UiPropertyValueKind.Rect, out var payload);
        value = held
            ? new UiElementRect(
                BinaryPrimitives.ReadUInt64LittleEndian(payload[UiAbi.UiElementRect.window..]),
                new Vector2(
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UiAbi.UiElementRect.x..]),
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UiAbi.UiElementRect.y..])),
                new Vector2(
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UiAbi.UiElementRect.width..]),
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UiAbi.UiElementRect.height..])))
            : default;
        return held;
    }

    internal void WriteTo(Span<byte> destination)
    {
        if (destination.Length < ByteLength)
            throw new ArgumentException($"A control property value needs {ByteLength} bytes.", nameof(destination));
        destination[..ByteLength].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, (uint)Kind);
        _payload.AsSpan().CopyTo(destination[PayloadOffset..]);
    }

    private bool Holds(UiPropertyValueKind kind, out ReadOnlySpan<byte> payload)
    {
        payload = _payload;
        return Kind == kind
            && UiPropertyValueLayout.TryPayloadBytes(kind, out int bytes)
            && payload.Length >= bytes;
    }

    private static uint U32(ReadOnlySpan<byte> bytes, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);

    private static UiLengthPercentage ReadLength(ReadOnlySpan<byte> record) => new(
        BinaryPrimitives.ReadSingleLittleEndian(record[UiAbi.UiLengthPercentage.value..]),
        (UiLengthPercentageUnit)U32(record, UiAbi.UiLengthPercentage.unit));

    private string ReadText(ReadOnlySpan<byte> reference)
    {
        int length = (int)U32(reference, UiAbi.UiStringRef.byte_len);
        return length == 0
            ? string.Empty
            : Encoding.UTF8.GetString(_arena.AsSpan((int)U32(reference, UiAbi.UiStringRef.offset), length));
    }

    private UiCollectionKey ReadKey(ReadOnlySpan<byte> record) => new(
        (UiCollectionKeyKind)U32(record, UiAbi.UiCollectionKey.kind),
        BinaryPrimitives.ReadInt64LittleEndian(record[UiAbi.UiCollectionKey.integer..]),
        ReadText(record[UiAbi.UiCollectionKey.text..]));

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

    private static void CheckCount(int count)
    {
        if (count > UiStyleWire.MaxListCount)
            throw new ArgumentOutOfRangeException(nameof(count), "Control property list exceeds the ABI limit.");
    }

    private static void Reference(Span<byte> bytes, int offset, int count)
    {
        UiStyleWire.UInt(bytes, count == 0 ? 0 : checked((uint)offset));
        UiStyleWire.UInt(bytes[4..], checked((uint)count));
    }
}
