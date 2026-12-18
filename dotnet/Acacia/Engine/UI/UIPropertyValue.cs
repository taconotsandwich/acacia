using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;
using Acacia.Engine.Input;

namespace Acacia.Engine.UI;

/// <summary>
/// Internal wire carrier for typed control-property commands and readbacks.
/// </summary>
internal readonly struct UIPropertyValue
{
    internal const int ByteLength = 112;
    private const int PayloadOffset = 8;

    private readonly byte[]? _payload;
    private readonly byte[]? _arena;

    private UIPropertyValue(UIPropertyValueKind kind, ulong low, ulong high)
    {
        Kind = kind;
        _payload = new byte[16];
        BinaryPrimitives.WriteUInt64LittleEndian(_payload, low);
        BinaryPrimitives.WriteUInt64LittleEndian(_payload.AsSpan(8), high);
        _arena = null;
    }

    private UIPropertyValue(UIPropertyValueKind kind, byte[] payload, byte[]? arena = null)
    {
        Kind = kind;
        _payload = payload;
        _arena = arena;
    }

    internal static UIPropertyValue FromWire(UIPropertyValueKind kind, byte[] payload, byte[]? arena) =>
        new(kind, payload, arena);

    internal int ArenaByteLength => _arena?.Length ?? 0;
    internal ReadOnlySpan<byte> Arena => _arena;
    internal UIPropertyValueKind Kind { get; }

    internal void WriteArenaTo(Span<byte> destination) => Arena.CopyTo(destination);

    internal static UIPropertyValue Boolean(bool value) => new(UIPropertyValueKind.Boolean, value ? 1u : 0u, 0);

    internal static UIPropertyValue Integer(long value) => new(UIPropertyValueKind.Integer, unchecked((ulong)value), 0);

    internal static UIPropertyValue Number(double value)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "A control property number must be finite.");
        return new UIPropertyValue(UIPropertyValueKind.Number, BitConverter.DoubleToUInt64Bits(value), 0);
    }

    internal static UIPropertyValue Position(UIPosition2 position)
    {
        byte[] payload = new byte[UIAbi.UIPosition2.Size];
        position.WriteTo(payload);
        return new UIPropertyValue(UIPropertyValueKind.Position2, payload);
    }

    internal static UIPropertyValue AssetId(Guid asset)
    {
        byte[] payload = new byte[16];
        asset.TryWriteBytes(payload, bigEndian: true, out _);
        return new UIPropertyValue(UIPropertyValueKind.AssetId, payload);
    }

    internal static UIPropertyValue Text(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] arena = Encoding.UTF8.GetBytes(text);
        byte[] payload = new byte[8];
        BinaryPrimitives.WriteUInt32LittleEndian(payload.AsSpan(4), checked((uint)arena.Length));
        return new UIPropertyValue(UIPropertyValueKind.String, payload, arena);
    }

    internal static UIPropertyValue Key(UICollectionKey key)
    {
        byte[] text = KeyText(key);
        byte[] payload = new byte[UIAbi.UICollectionKey.Size];
        WriteKey(payload, key, 0, text.Length);
        return new(UIPropertyValueKind.CollectionKey, payload, text);
    }

    internal static UIPropertyValue Keys(IReadOnlyList<UICollectionKey> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        CheckCount(keys.Count);
        const int record = UIAbi.UICollectionKey.Size;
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
        byte[] payload = new byte[UIAbi.UISliceRef.Size];
        Reference(payload, 0, keys.Count);
        return new(UIPropertyValueKind.CollectionKeyList, payload, arena);
    }

    internal static UIPropertyValue Range(UITextRange range)
    {
        byte[] @class = Encoding.UTF8.GetBytes(range.Class ?? throw new ArgumentNullException(nameof(range)));
        byte[] payload = new byte[UIAbi.UITextRange.Size];
        UIStyleWire.UInt(payload.AsSpan(UIAbi.UITextRange.start), range.Start);
        UIStyleWire.UInt(payload.AsSpan(UIAbi.UITextRange.end), range.End);
        Reference(payload.AsSpan(UIAbi.UITextRange.@class), 0, @class.Length);
        return new(UIPropertyValueKind.Range, payload, @class);
    }

    internal static UIPropertyValue Ranges(IReadOnlyList<UITextRange> ranges)
    {
        ArgumentNullException.ThrowIfNull(ranges);
        CheckCount(ranges.Count);
        const int record = UIAbi.UITextRange.Size;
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
            UIStyleWire.UInt(bytes[UIAbi.UITextRange.start..], ranges[i].Start);
            UIStyleWire.UInt(bytes[UIAbi.UITextRange.end..], ranges[i].End);
            Reference(bytes[UIAbi.UITextRange.@class..], offset, classes[i].Length);
            classes[i].CopyTo(arena.AsSpan(offset));
            offset += classes[i].Length;
        }
        byte[] payload = new byte[UIAbi.UISliceRef.Size];
        Reference(payload, 0, ranges.Count);
        return new(UIPropertyValueKind.RangeList, payload, arena);
    }

    internal bool TryGetBoolean(out bool value)
    {
        bool held = Holds(UIPropertyValueKind.Boolean, out var payload);
        value = held && U32(payload, 0) != 0;
        return held;
    }

    internal bool TryGetInteger(out long value)
    {
        bool held = Holds(UIPropertyValueKind.Integer, out var payload);
        value = held ? BinaryPrimitives.ReadInt64LittleEndian(payload) : default;
        return held;
    }

    internal bool TryGetNumber(out double value)
    {
        bool held = Holds(UIPropertyValueKind.Number, out var payload);
        value = held ? BinaryPrimitives.ReadDoubleLittleEndian(payload) : default;
        return held;
    }

    internal bool TryGetAssetId(out Guid value)
    {
        bool held = Holds(UIPropertyValueKind.AssetId, out var payload);
        value = held ? new Guid(payload[..16], bigEndian: true) : default;
        return held;
    }

    internal bool TryGetText(out string value)
    {
        bool held = Holds(UIPropertyValueKind.String, out var payload);
        value = held ? ReadText(payload) : string.Empty;
        return held;
    }

    internal bool TryGetPosition(out UIPosition2 value)
    {
        bool held = Holds(UIPropertyValueKind.Position2, out var payload);
        value = held
            ? new UIPosition2(ReadLength(payload[UIAbi.UIPosition2.x..]), ReadLength(payload[UIAbi.UIPosition2.y..]))
            : default;
        return held;
    }

    internal bool TryGetKey(out UICollectionKey value)
    {
        bool held = Holds(UIPropertyValueKind.CollectionKey, out var payload);
        value = held ? ReadKey(payload) : default;
        return held;
    }

    internal bool TryGetKeys(out ImmutableArray<UICollectionKey> value)
    {
        value = [];
        if (!Holds(UIPropertyValueKind.CollectionKeyList, out var payload))
            return false;
        int count = (int)U32(payload, 4);
        ReadOnlySpan<byte> records = _arena.AsSpan((int)U32(payload, 0), count * UIAbi.UICollectionKey.Size);
        var keys = ImmutableArray.CreateBuilder<UICollectionKey>(count);
        for (int i = 0; i < count; i++)
            keys.Add(ReadKey(records.Slice(i * UIAbi.UICollectionKey.Size, UIAbi.UICollectionKey.Size)));
        value = keys.MoveToImmutable();
        return true;
    }

    internal bool TryGetRange(out UITextRange value)
    {
        bool held = Holds(UIPropertyValueKind.Range, out var payload);
        value = held
            ? new UITextRange(
                U32(payload, UIAbi.UITextRange.start),
                U32(payload, UIAbi.UITextRange.end),
                ReadText(payload[UIAbi.UITextRange.@class..])
            )
            : default;
        return held;
    }

    internal bool TryGetRanges(out ImmutableArray<UITextRange> value)
    {
        value = [];
        if (!Holds(UIPropertyValueKind.RangeList, out var payload))
            return false;
        int count = (int)U32(payload, 4);
        ReadOnlySpan<byte> records = _arena.AsSpan((int)U32(payload, 0), count * UIAbi.UITextRange.Size);
        var ranges = ImmutableArray.CreateBuilder<UITextRange>(count);
        for (int i = 0; i < count; i++)
        {
            ReadOnlySpan<byte> record = records.Slice(i * UIAbi.UITextRange.Size, UIAbi.UITextRange.Size);
            ranges.Add(
                new UITextRange(
                    U32(record, UIAbi.UITextRange.start),
                    U32(record, UIAbi.UITextRange.end),
                    ReadText(record[UIAbi.UITextRange.@class..])
                )
            );
        }
        value = ranges.MoveToImmutable();
        return true;
    }

    internal bool TryGetRect(out UIElementRect value)
    {
        bool held = Holds(UIPropertyValueKind.Rect, out var payload);
        value = held
            ? new UIElementRect(
                BinaryPrimitives.ReadUInt64LittleEndian(payload[UIAbi.UIElementRect.window..]),
                new Vector2(
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UIAbi.UIElementRect.x..]),
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UIAbi.UIElementRect.y..])
                ),
                new Vector2(
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UIAbi.UIElementRect.width..]),
                    BinaryPrimitives.ReadSingleLittleEndian(payload[UIAbi.UIElementRect.height..])
                )
            )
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

    private bool Holds(UIPropertyValueKind kind, out ReadOnlySpan<byte> payload)
    {
        payload = _payload;
        return Kind == kind && UIPropertyValueLayout.TryPayloadBytes(kind, out int bytes) && payload.Length >= bytes;
    }

    private static uint U32(ReadOnlySpan<byte> bytes, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);

    private static UILengthPercentage ReadLength(ReadOnlySpan<byte> record) =>
        new(
            BinaryPrimitives.ReadSingleLittleEndian(record[UIAbi.UILengthPercentage.value..]),
            (UILengthPercentageUnit)U32(record, UIAbi.UILengthPercentage.unit)
        );

    private string ReadText(ReadOnlySpan<byte> reference)
    {
        int length = (int)U32(reference, UIAbi.UIStringRef.byte_len);
        return length == 0
            ? string.Empty
            : Encoding.UTF8.GetString(_arena.AsSpan((int)U32(reference, UIAbi.UIStringRef.offset), length));
    }

    private UICollectionKey ReadKey(ReadOnlySpan<byte> record) =>
        new(
            (UICollectionKeyKind)U32(record, UIAbi.UICollectionKey.kind),
            BinaryPrimitives.ReadInt64LittleEndian(record[UIAbi.UICollectionKey.integer..]),
            ReadText(record[UIAbi.UICollectionKey.text..])
        );

    private static byte[] KeyText(UICollectionKey key) =>
        key.Kind switch
        {
            UICollectionKeyKind.Integer => [],
            UICollectionKeyKind.Text => Encoding.UTF8.GetBytes(
                key.Text ?? throw new ArgumentNullException(nameof(key))
            ),
            _ => throw new ArgumentOutOfRangeException(nameof(key)),
        };

    private static void WriteKey(Span<byte> record, UICollectionKey key, int textOffset, int textLength)
    {
        UIStyleWire.UInt(record, (uint)key.Kind);
        if (key.Kind == UICollectionKeyKind.Integer)
            BinaryPrimitives.WriteInt64LittleEndian(record[UIAbi.UICollectionKey.integer..], key.Integer);
        Reference(record[UIAbi.UICollectionKey.text..], textOffset, textLength);
    }

    private static void CheckCount(int count)
    {
        if (count > UIStyleWire.MaxListCount)
            throw new ArgumentOutOfRangeException(nameof(count), "Control property list exceeds the ABI limit.");
    }

    private static void Reference(Span<byte> bytes, int offset, int count)
    {
        UIStyleWire.UInt(bytes, count == 0 ? 0 : checked((uint)offset));
        UIStyleWire.UInt(bytes[4..], checked((uint)count));
    }
}
