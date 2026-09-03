using System.Buffers.Binary;

namespace Acacia.Engine.UI;

/// <summary>
/// Which payload a <see cref="UiStyleValue"/> carries. The numbers are the
/// engine's own and are fixed by the checked ABI manifest.
/// </summary>
public enum UiStyleValueKind : uint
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
/// The unit a <see cref="UiStyleValue"/> length is expressed in. The engine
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
/// <remarks>
/// Every payload a style longhand accepts today fits in sixteen bytes, which
/// is what this carries; the record on the wire is
/// <see cref="ByteLength"/> bytes with its tail zeroed.
/// </remarks>
public readonly struct UiStyleValue
{
    /// <summary>Byte length of the wire record.</summary>
    public const int ByteLength = 112;

    /// <summary>Where the payload starts in the wire record.</summary>
    private const int PayloadOffset = 8;

    private readonly ulong _low;
    private readonly ulong _high;

    private UiStyleValue(UiStyleValueKind kind, ulong low, ulong high)
    {
        Kind = kind;
        _low = low;
        _high = high;
    }

    /// <summary>Which payload this value carries.</summary>
    public UiStyleValueKind Kind { get; }

    /// <summary>
    /// A property keyword, named by the identifier its spelling carries. The
    /// same keyword is the same number for every property that accepts it;
    /// which properties those are is the engine's business, and one that does
    /// not accept it refuses the write.
    /// </summary>
    public static UiStyleValue Keyword(UiKeywordId keyword) =>
        new(UiStyleValueKind.Keyword, (uint)keyword, 0);

    /// <summary>A signed integer, such as a z-index or a repeat count.</summary>
    public static UiStyleValue Integer(long value) =>
        new(UiStyleValueKind.Integer, unchecked((ulong)value), 0);

    /// <summary>A finite number, such as an opacity or a flex factor.</summary>
    public static UiStyleValue Number(double value)
    {
        ThrowIfNotFinite(value, nameof(value));
        return new UiStyleValue(UiStyleValueKind.Number, BitConverter.DoubleToUInt64Bits(value), 0);
    }

    /// <summary>A length in logical pixels.</summary>
    public static UiStyleValue Pixels(float value) => Length(value, UiLengthPercentageUnit.Px);

    /// <summary>A percentage of the resolved reference length.</summary>
    public static UiStyleValue Percent(float value) =>
        Length(value, UiLengthPercentageUnit.Percent);

    /// <summary>A length or percentage in the unit given.</summary>
    public static UiStyleValue Length(float value, UiLengthPercentageUnit unit)
    {
        EnumGuards.ThrowIfUndefined(unit, nameof(unit));
        return new UiStyleValue(UiStyleValueKind.LengthPercentage, PackLength(value, unit), 0);
    }

    /// <summary>A linear RGBA color.</summary>
    public static UiStyleValue Color(float red, float green, float blue, float alpha) =>
        new(
            UiStyleValueKind.Color,
            PackFloats(red, green),
            PackFloats(blue, alpha));

    /// <summary>A two-axis position, such as a background position.</summary>
    public static UiStyleValue Position(
        float x,
        UiLengthPercentageUnit xUnit,
        float y,
        UiLengthPercentageUnit yUnit)
    {
        EnumGuards.ThrowIfUndefined(xUnit, nameof(xUnit));
        EnumGuards.ThrowIfUndefined(yUnit, nameof(yUnit));
        return new UiStyleValue(
            UiStyleValueKind.Position2,
            PackLength(x, xUnit),
            PackLength(y, yUnit));
    }

    /// <summary>
    /// A string that lives in the arena travelling with the value, given as the
    /// byte offset it starts at and how many bytes it is.
    /// </summary>
    internal static UiStyleValue Text(int offset, int byteLength)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(offset);
        ArgumentOutOfRangeException.ThrowIfNegative(byteLength);
        ulong reference = (uint)offset | ((ulong)(uint)byteLength << 32);
        return new UiStyleValue(UiStyleValueKind.String, reference, 0);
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
        BinaryPrimitives.WriteUInt64LittleEndian(destination[PayloadOffset..], _low);
        BinaryPrimitives.WriteUInt64LittleEndian(destination[(PayloadOffset + 8)..], _high);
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
