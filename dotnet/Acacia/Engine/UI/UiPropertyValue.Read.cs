using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// Taking a value apart. Each reader answers whether the value carries that
/// kind, so a caller asks for what it expects instead of switching on
/// <see cref="Kind"/>; a value of another kind leaves the result empty.
/// </summary>
public readonly partial struct UiPropertyValue
{
    /// <summary>A value decoded from a message, with its references already local to <paramref name="arena"/>.</summary>
    internal static UiPropertyValue FromWire(UiPropertyValueKind kind, byte[] payload, byte[]? arena) =>
        new(kind, payload, arena);

    public bool TryGetKeyword(out UiKeywordId value)
    {
        bool held = Holds(UiPropertyValueKind.Keyword, out var payload);
        value = held ? (UiKeywordId)U32(payload, 0) : default;
        return held;
    }

    public bool TryGetBoolean(out bool value)
    {
        bool held = Holds(UiPropertyValueKind.Boolean, out var payload);
        value = held && U32(payload, 0) != 0;
        return held;
    }

    public bool TryGetInteger(out long value)
    {
        bool held = Holds(UiPropertyValueKind.Integer, out var payload);
        value = held ? BinaryPrimitives.ReadInt64LittleEndian(payload) : default;
        return held;
    }

    public bool TryGetNumber(out double value)
    {
        bool held = Holds(UiPropertyValueKind.Number, out var payload);
        value = held ? BinaryPrimitives.ReadDoubleLittleEndian(payload) : default;
        return held;
    }

    public bool TryGetLength(out UiLengthPercentage value)
    {
        bool held = Holds(UiPropertyValueKind.LengthPercentage, out var payload);
        value = held ? ReadLength(payload) : default;
        return held;
    }

    /// <summary>An angle, in radians.</summary>
    public bool TryGetAngle(out float radians)
    {
        bool held = Holds(UiPropertyValueKind.Angle, out var payload);
        radians = held ? BinaryPrimitives.ReadSingleLittleEndian(payload) : default;
        return held;
    }

    /// <summary>A duration, in seconds.</summary>
    public bool TryGetDuration(out float seconds)
    {
        bool held = Holds(UiPropertyValueKind.Duration, out var payload);
        seconds = held ? BinaryPrimitives.ReadSingleLittleEndian(payload) : default;
        return held;
    }

    /// <summary>An authored sRGB RGBA color.</summary>
    public bool TryGetColor(out Mathematics.Color value)
    {
        bool held = Holds(UiPropertyValueKind.Color, out var payload);
        value = held
            ? new Mathematics.Color(
                BinaryPrimitives.ReadSingleLittleEndian(payload),
                BinaryPrimitives.ReadSingleLittleEndian(payload[4..]),
                BinaryPrimitives.ReadSingleLittleEndian(payload[8..]),
                BinaryPrimitives.ReadSingleLittleEndian(payload[12..]))
            : default;
        return held;
    }

    /// <summary>A two-component float vector.</summary>
    public bool TryGetVec2(out Vector2 value)
    {
        bool held = Holds(UiPropertyValueKind.Vec2, out var payload);
        value = held
            ? new Vector2(
                BinaryPrimitives.ReadSingleLittleEndian(payload),
                BinaryPrimitives.ReadSingleLittleEndian(payload[4..]))
            : default;
        return held;
    }

    /// <summary>A three-component float vector.</summary>
    public bool TryGetVec3(out Vector3 value)
    {
        bool held = Holds(UiPropertyValueKind.Vec3, out var payload);
        value = held
            ? new Vector3(
                BinaryPrimitives.ReadSingleLittleEndian(payload),
                BinaryPrimitives.ReadSingleLittleEndian(payload[4..]),
                BinaryPrimitives.ReadSingleLittleEndian(payload[8..]))
            : default;
        return held;
    }

    /// <summary>A four-component float vector.</summary>
    public bool TryGetVec4(out Vector4 value)
    {
        bool held = Holds(UiPropertyValueKind.Vec4, out var payload);
        value = held
            ? new Vector4(
                BinaryPrimitives.ReadSingleLittleEndian(payload),
                BinaryPrimitives.ReadSingleLittleEndian(payload[4..]),
                BinaryPrimitives.ReadSingleLittleEndian(payload[8..]),
                BinaryPrimitives.ReadSingleLittleEndian(payload[12..]))
            : default;
        return held;
    }

    public bool TryGetAssetId(out Guid value)
    {
        bool held = Holds(UiPropertyValueKind.AssetId, out var payload);
        value = held ? new Guid(payload[..16], bigEndian: true) : default;
        return held;
    }

    public bool TryGetText(out string value)
    {
        bool held = Holds(UiPropertyValueKind.String, out var payload);
        value = held ? ReadText(payload) : string.Empty;
        return held;
    }

    public bool TryGetPosition(out UiPosition2 value)
    {
        bool held = Holds(UiPropertyValueKind.Position2, out var payload);
        value = held
            ? new UiPosition2(ReadLength(payload[UiAbi.UiPosition2.x..]), ReadLength(payload[UiAbi.UiPosition2.y..]))
            : default;
        return held;
    }

    public bool TryGetKey(out UiCollectionKey value)
    {
        bool held = Holds(UiPropertyValueKind.CollectionKey, out var payload);
        value = held ? ReadKey(payload) : default;
        return held;
    }

    public bool TryGetKeys(out ImmutableArray<UiCollectionKey> value)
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

    public bool TryGetRange(out UiTextRange value)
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

    public bool TryGetRanges(out ImmutableArray<UiTextRange> value)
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

    public bool TryGetRect(out UiElementRect value)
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

    /// <summary>
    /// Whether this value carries <paramref name="kind"/>. The value a
    /// <c>default</c> struct holds carries nothing, whatever its kind says.
    /// </summary>
    private bool Holds(UiPropertyValueKind kind, out ReadOnlySpan<byte> payload)
    {
        payload = _payload;
        return Kind == kind && payload.Length >= UiPropertyValueLayout.PayloadBytes(kind);
    }

    private static uint U32(ReadOnlySpan<byte> bytes, int offset) =>
        BinaryPrimitives.ReadUInt32LittleEndian(bytes[offset..]);

    private static UiLengthPercentage ReadLength(ReadOnlySpan<byte> record) => new(
        BinaryPrimitives.ReadSingleLittleEndian(record[UiAbi.UiLengthPercentage.value..]),
        (UiLengthPercentageUnit)U32(record, UiAbi.UiLengthPercentage.unit));

    /// <summary>The text one reference into this value's arena names.</summary>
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
}
