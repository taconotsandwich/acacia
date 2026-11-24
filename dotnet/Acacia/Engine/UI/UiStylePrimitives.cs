using System.Buffers.Binary;
using System.Numerics;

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

public readonly record struct UiEdgeSizes(
    UiLengthPercentage Top, UiLengthPercentage Right,
    UiLengthPercentage Bottom, UiLengthPercentage Left)
{
    internal void WriteTo(Span<byte> bytes)
    {
        Top.WriteTo(bytes);
        Right.WriteTo(bytes[8..]);
        Bottom.WriteTo(bytes[16..]);
        Left.WriteTo(bytes[24..]);
    }
}

public readonly record struct UiCornerRadii(
    UiPosition2 TopLeft, UiPosition2 TopRight,
    UiPosition2 BottomRight, UiPosition2 BottomLeft)
{
    internal void WriteTo(Span<byte> bytes)
    {
        TopLeft.WriteTo(bytes);
        TopRight.WriteTo(bytes[16..]);
        BottomRight.WriteTo(bytes[32..]);
        BottomLeft.WriteTo(bytes[48..]);
    }
}

public readonly record struct UiShadow(
    UiLengthPercentage OffsetX, UiLengthPercentage OffsetY,
    UiLengthPercentage Blur, UiLengthPercentage Spread, Vector4 Color, bool Inset = false)
{
    internal void WriteTo(Span<byte> bytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(Blur.Value);
        OffsetX.WriteTo(bytes);
        OffsetY.WriteTo(bytes[8..]);
        Blur.WriteTo(bytes[16..]);
        Spread.WriteTo(bytes[24..]);
        UiStyleWire.Color(bytes[32..], Color);
        UiStyleWire.UInt(bytes[48..], Inset ? 1u : 0u);
    }
}

public readonly record struct UiGradientStop(Vector4 Color, UiLengthPercentage? Position = null)
{
    internal void WriteTo(Span<byte> bytes)
    {
        UiStyleWire.Color(bytes, Color);
        if (Position is { } position)
        {
            UiStyleWire.UInt(bytes[16..], 1);
            position.WriteTo(bytes[24..]);
        }
    }
}

/// <summary>
/// A span of an element's text: UTF-8 byte offsets into the text, and the
/// stylesheet class the span is drawn in, empty for a span that carries only
/// its two ends.
/// </summary>
public readonly record struct UiTextRange(uint Start, uint End, string Class);

public enum UiRadialGradientShape : uint { Circle, Ellipse }
public enum UiFillRule : uint { NonZero, EvenOdd }
public enum UiStepPosition : uint { JumpStart, JumpEnd, JumpNone, JumpBoth }

internal static class UiStyleWire
{
    internal const int MaxListCount = 1024 * 1024;

    internal static void UInt(Span<byte> bytes, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);

    internal static void Float(Span<byte> bytes, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "Style values must be finite.");
        BinaryPrimitives.WriteSingleLittleEndian(bytes, value);
    }

    internal static void Color(Span<byte> bytes, Vector4 value)
    {
        Float(bytes, value.X);
        Float(bytes[4..], value.Y);
        Float(bytes[8..], value.Z);
        Float(bytes[12..], value.W);
    }
}
