using System.Buffers.Binary;

namespace Acacia.Engine.UI;

/// <summary>
/// Which payload a <see cref="UiPropertyValue"/> carries. The numbers are the
/// engine's own and are fixed by the checked ABI manifest.
/// </summary>
public enum UiPropertyValueKind : uint
{
    Keyword = 0,
    Boolean = 1,
    Integer = 2,
    Number = 3,
    LengthPercentage = 4,
    Angle = 5,
    Duration = 6,
    Color = 7,
    AssetId = 8,
    String = 9,
    Position2 = 10,
    TrackList = 11,
    TransformList = 12,
    ShadowList = 13,
    Gradient = 14,
    ClipPath = 15,
    FilterList = 16,
    TimingFunctionList = 17,
    PropertyIdList = 18,
    AnimationNameList = 19,
}

/// <summary>
/// The unit a <see cref="UiPropertyValue"/> length is expressed in. The engine
/// stores logical pixels and percentages; a unit whose meaning depends on the
/// element it lands on is refused by the write rather than resolved later.
/// </summary>
public enum UiLengthPercentageUnit : uint
{
    Px = 0,
    Percent = 1,
    Em = 2,
    Rem = 3,
    Vw = 4,
    Vh = 5,
    Vmin = 6,
    Vmax = 7,
}

/// <summary>
/// One canonical typed style value: the payload a longhand takes, named by its
/// kind. This is the value the engine's own property registry reads, so a
/// style write composes no CSS and the engine parses none.
/// </summary>
public readonly partial struct UiPropertyValue
{
    /// <summary>Byte length of the wire record.</summary>
    public const int ByteLength = 112;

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

    /// <summary>A linear RGBA color.</summary>
    public static UiPropertyValue Color(float red, float green, float blue, float alpha) =>
        new(
            UiPropertyValueKind.Color,
            PackFloats(red, green),
            PackFloats(blue, alpha));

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
