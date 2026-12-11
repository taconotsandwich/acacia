using System.Buffers.Binary;

namespace Acacia.Engine.UI;

public readonly record struct UiLengthPercentage(float Value, UiLengthPercentageUnit Unit)
{
    public static UiLengthPercentage Pixels(float value) => new(value, UiLengthPercentageUnit.Px);
    public static UiLengthPercentage Percent(float value) => new(value, UiLengthPercentageUnit.Percent);

    internal void WriteTo(Span<byte> bytes)
    {
        EnumGuards.ThrowIfUndefined(Unit, nameof(Unit));
        UiStyleWire.Float(bytes, Value);
        UiStyleWire.UInt(bytes[4..], (uint)Unit);
    }
}

public readonly record struct UiPosition2(UiLengthPercentage X, UiLengthPercentage Y)
{
    public static UiPosition2 Pixels(float x, float y) =>
        new(UiLengthPercentage.Pixels(x), UiLengthPercentage.Pixels(y));

    internal void WriteTo(Span<byte> bytes)
    {
        X.WriteTo(bytes);
        Y.WriteTo(bytes[8..]);
    }
}

/// <summary>
/// A span of an element's text: UTF-8 byte offsets into the text, and the
/// stylesheet class the span is drawn in, empty for a span that carries only
/// its two ends.
/// </summary>
public readonly record struct UiTextRange(uint Start, uint End, string Class);

public enum UiFillRule : uint { NonZero, EvenOdd }

internal static class UiStyleWire
{
    internal const int MaxListCount = 1024 * 1024;

    internal static void UInt(Span<byte> bytes, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);

    internal static void Float(Span<byte> bytes, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "Values must be finite.");
        BinaryPrimitives.WriteSingleLittleEndian(bytes, value);
    }
}
