using System.Buffers.Binary;

namespace Acacia.Engine.UI;

public readonly record struct UILengthPercentage(float Value, UILengthPercentageUnit Unit)
{
    public static UILengthPercentage Pixels(float value) => new(value, UILengthPercentageUnit.Px);
    public static UILengthPercentage Percent(float value) => new(value, UILengthPercentageUnit.Percent);

    internal void WriteTo(Span<byte> bytes)
    {
        EnumGuards.ThrowIfUndefined(Unit, nameof(Unit));
        UIStyleWire.Float(bytes, Value);
        UIStyleWire.UInt(bytes[4..], (uint)Unit);
    }
}

public readonly record struct UIPosition2(UILengthPercentage X, UILengthPercentage Y)
{
    public static UIPosition2 Pixels(float x, float y) =>
        new(UILengthPercentage.Pixels(x), UILengthPercentage.Pixels(y));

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
public readonly record struct UITextRange(uint Start, uint End, string Class);

public enum UIFillRule : uint { NonZero, EvenOdd }

internal static class UIStyleWire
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
