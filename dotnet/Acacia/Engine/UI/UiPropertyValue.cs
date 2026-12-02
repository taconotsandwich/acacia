using System.Buffers.Binary;
using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>
/// One canonical typed value of a property: the payload a style longhand or a
/// piece of element state takes, named by its kind. This is the value the
/// engine's own property registry reads and answers with, so a write composes
/// no CSS and the engine parses none.
/// </summary>
public readonly partial struct UiPropertyValue
{
    /// <summary>Byte length of the wire record.</summary>
    public const int ByteLength = 112;

    /// <summary>
    /// The canonical <see cref="global::Acacia.Engine.ValueShape"/> this property value projects onto,
    /// or <see langword="null"/> for compound CSS values and non-<c>px</c>/non-<c>%</c> lengths.
    /// </summary>
    public global::Acacia.Engine.ValueShape? ValueShape => Kind switch
    {
        UiPropertyValueKind.Keyword => global::Acacia.Engine.ValueShape.Id,
        UiPropertyValueKind.Boolean => global::Acacia.Engine.ValueShape.Bool,
        UiPropertyValueKind.Integer => global::Acacia.Engine.ValueShape.Int,
        UiPropertyValueKind.Number => global::Acacia.Engine.ValueShape.Float,
        UiPropertyValueKind.LengthPercentage =>
            TryGetLength(out var length)
            && length.Unit is UiLengthPercentageUnit.Px or UiLengthPercentageUnit.Percent
                ? global::Acacia.Engine.ValueShape.Length
                : null,
        UiPropertyValueKind.Angle => global::Acacia.Engine.ValueShape.Float,
        UiPropertyValueKind.Duration => global::Acacia.Engine.ValueShape.Float,
        UiPropertyValueKind.Color => global::Acacia.Engine.ValueShape.Color,
        UiPropertyValueKind.AssetId => global::Acacia.Engine.ValueShape.Asset,
        UiPropertyValueKind.String => global::Acacia.Engine.ValueShape.String,
        UiPropertyValueKind.PropertyIdList => global::Acacia.Engine.ValueShape.List,
        UiPropertyValueKind.AnimationNameList => global::Acacia.Engine.ValueShape.List,
        UiPropertyValueKind.CollectionKey =>
            TryGetKey(out var key) ? key.ValueShape : null,
        UiPropertyValueKind.CollectionKeyList => global::Acacia.Engine.ValueShape.List,
        UiPropertyValueKind.Vec2 => global::Acacia.Engine.ValueShape.Vec2,
        UiPropertyValueKind.Vec3 => global::Acacia.Engine.ValueShape.Vec3,
        UiPropertyValueKind.Vec4 => global::Acacia.Engine.ValueShape.Vec4,
        _ => null,
    };

    /// <summary>Where the payload starts in the wire record.</summary>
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

    public int ArenaByteLength => _arena?.Length ?? 0;
    internal ReadOnlySpan<byte> Arena => _arena;

    public void WriteArenaTo(Span<byte> destination) => Arena.CopyTo(destination);

    /// <summary>Which payload this value carries.</summary>
    public UiPropertyValueKind Kind { get; }

    /// <summary>
    /// A property keyword, named by the identifier its spelling carries. The
    /// same keyword is the same number for every property that accepts it;
    /// which properties those are is the engine's business, and one that does
    /// not accept it refuses the write.
    /// </summary>
    public static UiPropertyValue Keyword(UiKeywordId keyword) =>
        new(UiPropertyValueKind.Keyword, (uint)keyword, 0);

    /// <summary>A boolean, such as whether a control is checked.</summary>
    public static UiPropertyValue Boolean(bool value) =>
        new(UiPropertyValueKind.Boolean, value ? 1u : 0u, 0);

    /// <summary>A signed integer, such as a z-index or a repeat count.</summary>
    public static UiPropertyValue Integer(long value) =>
        new(UiPropertyValueKind.Integer, unchecked((ulong)value), 0);

    /// <summary>A finite number, such as an opacity or a flex factor.</summary>
    public static UiPropertyValue Number(double value)
    {
        ThrowIfNotFinite(value, nameof(value));
        return new UiPropertyValue(UiPropertyValueKind.Number, BitConverter.DoubleToUInt64Bits(value), 0);
    }

    /// <summary>A length in logical pixels.</summary>
    public static UiPropertyValue Pixels(float value) => Length(value, UiLengthPercentageUnit.Px);

    /// <summary>A percentage of the resolved reference length.</summary>
    public static UiPropertyValue Percent(float value) =>
        Length(value, UiLengthPercentageUnit.Percent);

    /// <summary>A length or percentage in the unit given.</summary>
    public static UiPropertyValue Length(float value, UiLengthPercentageUnit unit)
    {
        EnumGuards.ThrowIfUndefined(unit, nameof(unit));
        return new UiPropertyValue(UiPropertyValueKind.LengthPercentage, PackLength(value, unit), 0);
    }

    /// <summary>An authored sRGB RGBA color.</summary>
    public static UiPropertyValue Color(float red, float green, float blue, float alpha) =>
        new(
            UiPropertyValueKind.Color,
            PackFloats(red, green),
            PackFloats(blue, alpha));

    /// <summary>An authored sRGB RGBA color.</summary>
    public static UiPropertyValue Color(Mathematics.Color value) => Color(value.R, value.G, value.B, value.A);

    /// <summary>A two-component float vector.</summary>
    public static UiPropertyValue Vec2(float x, float y) =>
        new(UiPropertyValueKind.Vec2, PackFloats(x, y), 0);

    /// <summary>A two-component float vector.</summary>
    public static UiPropertyValue Vec2(Vector2 value) => Vec2(value.X, value.Y);

    /// <summary>A three-component float vector.</summary>
    public static UiPropertyValue Vec3(float x, float y, float z)
    {
        ThrowIfNotFinite(z, nameof(z));
        return new(UiPropertyValueKind.Vec3, PackFloats(x, y), BitConverter.SingleToUInt32Bits(z));
    }

    /// <summary>A three-component float vector.</summary>
    public static UiPropertyValue Vec3(Vector3 value) => Vec3(value.X, value.Y, value.Z);

    /// <summary>A four-component float vector.</summary>
    public static UiPropertyValue Vec4(float x, float y, float z, float w) =>
        new(UiPropertyValueKind.Vec4, PackFloats(x, y), PackFloats(z, w));

    /// <summary>A four-component float vector.</summary>
    public static UiPropertyValue Vec4(Vector4 value) => Vec4(value.X, value.Y, value.Z, value.W);

    /// <summary>A two-axis position, such as a background position.</summary>
    public static UiPropertyValue Position(
        float x,
        UiLengthPercentageUnit xUnit,
        float y,
        UiLengthPercentageUnit yUnit)
    {
        EnumGuards.ThrowIfUndefined(xUnit, nameof(xUnit));
        EnumGuards.ThrowIfUndefined(yUnit, nameof(yUnit));
        return new UiPropertyValue(
            UiPropertyValueKind.Position2,
            PackLength(x, xUnit),
            PackLength(y, yUnit));
    }

    /// <summary>A two-axis position.</summary>
    public static UiPropertyValue Position(UiPosition2 position)
    {
        byte[] payload = new byte[UiAbi.UiPosition2.Size];
        position.WriteTo(payload);
        return new UiPropertyValue(UiPropertyValueKind.Position2, payload);
    }

    /// <summary>An asset, such as the image an element shows.</summary>
    public static UiPropertyValue AssetId(Guid asset)
    {
        // Asset identifiers cross the boundary as RFC 4122 big-endian bytes.
        byte[] payload = new byte[16];
        asset.TryWriteBytes(payload, bigEndian: true, out _);
        return new UiPropertyValue(UiPropertyValueKind.AssetId, payload);
    }

    /// <summary>
    /// A literal UTF-8 string owned by the value's arena.
    /// </summary>
    public static UiPropertyValue Text(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] arena = System.Text.Encoding.UTF8.GetBytes(text);
        byte[] payload = new byte[8];
        BinaryPrimitives.WriteUInt32LittleEndian(payload.AsSpan(4), checked((uint)arena.Length));
        return new UiPropertyValue(UiPropertyValueKind.String, payload, arena);
    }

    /// <summary>
    /// Write this value as the wire record the engine decodes, which is
    /// <see cref="ByteLength"/> bytes with everything the payload does not use
    /// left zero.
    /// </summary>
    public void WriteTo(Span<byte> destination)
    {
        if (destination.Length < ByteLength)
            throw new ArgumentException(
                $"A canonical style value needs {ByteLength} bytes.",
                nameof(destination));
        destination[..ByteLength].Clear();
        BinaryPrimitives.WriteUInt32LittleEndian(destination, (uint)Kind);
        _payload.AsSpan().CopyTo(destination[PayloadOffset..]);
    }

    private static ulong PackLength(float value, UiLengthPercentageUnit unit)
    {
        ThrowIfNotFinite(value, nameof(value));
        return BitConverter.SingleToUInt32Bits(value) | ((ulong)(uint)unit << 32);
    }

    private static ulong PackFloats(float low, float high)
    {
        ThrowIfNotFinite(low, nameof(low));
        ThrowIfNotFinite(high, nameof(high));
        return BitConverter.SingleToUInt32Bits(low)
            | ((ulong)BitConverter.SingleToUInt32Bits(high) << 32);
    }

    private static void ThrowIfNotFinite(double value, string parameterName)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(
                parameterName,
                "A canonical style value must be finite.");
    }
}
