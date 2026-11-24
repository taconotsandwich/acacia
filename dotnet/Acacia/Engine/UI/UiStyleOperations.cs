using System.Numerics;

namespace Acacia.Engine.UI;

public readonly struct UiTransformOp
{
    private readonly byte[]? _bytes;
    private UiTransformOp(byte[] bytes) => _bytes = bytes;

    public static UiTransformOp Translate(UiPosition2 offset)
    {
        byte[] bytes = new byte[UiAbi.UiTransformOp.Size];
        offset.WriteTo(bytes.AsSpan(4));
        return new(bytes);
    }

    public static UiTransformOp Scale(float x, float y)
    {
        byte[] bytes = new byte[UiAbi.UiTransformOp.Size];
        UiStyleWire.UInt(bytes, 1);
        UiStyleWire.Float(bytes.AsSpan(4), x);
        UiStyleWire.Float(bytes.AsSpan(8), y);
        return new(bytes);
    }

    public static UiTransformOp Rotate(float radians)
    {
        byte[] bytes = new byte[UiAbi.UiTransformOp.Size];
        UiStyleWire.UInt(bytes, 2);
        UiStyleWire.Float(bytes.AsSpan(4), radians);
        return new(bytes);
    }

    /// <summary>Moves the element <paramref name="distance"/> pixels towards the viewer.</summary>
    public static UiTransformOp TranslateZ(float distance) => Floats(UiAbi.UiTransformOp.TranslateZ, [distance]);

    public static UiTransformOp Scale3d(float x, float y, float z) => Floats(UiAbi.UiTransformOp.Scale3d, [x, y, z]);

    /// <summary>Turns the element about the axis towards (x, y, z), clockwise looking along it.</summary>
    public static UiTransformOp Rotate3d(float x, float y, float z, float radians) =>
        Floats(UiAbi.UiTransformOp.Rotate3d, [x, y, z, radians]);

    /// <summary>Sees the element from an eye <paramref name="distance"/> pixels in front of it.</summary>
    public static UiTransformOp Perspective(float distance)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(distance);
        return Floats(UiAbi.UiTransformOp.Perspective, [distance]);
    }

    /// <summary>A whole 4x4 matrix, its sixteen numbers column by column, as CSS's <c>matrix3d()</c> writes them.</summary>
    public static UiTransformOp Matrix3d(ReadOnlySpan<float> columns)
    {
        if (columns.Length != 16)
            throw new ArgumentOutOfRangeException(nameof(columns), "A 4x4 matrix has sixteen numbers.");
        return Floats(UiAbi.UiTransformOp.Matrix3d, columns);
    }

    private static UiTransformOp Floats(uint kind, ReadOnlySpan<float> values)
    {
        byte[] bytes = new byte[UiAbi.UiTransformOp.Size];
        UiStyleWire.UInt(bytes, kind);
        for (int index = 0; index < values.Length; index++)
            UiStyleWire.Float(bytes.AsSpan(UiAbi.UiTransformOp.Payload + 4 * index), values[index]);
        return new(bytes);
    }

    internal void WriteTo(Span<byte> bytes) => _bytes.AsSpan().CopyTo(bytes);
}

public readonly struct UiFilterItem
{
    private readonly byte[]? _bytes;
    private UiFilterItem(byte[] bytes) => _bytes = bytes;

    public static UiFilterItem Blur(UiLengthPercentage radius)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(radius.Value);
        byte[] bytes = new byte[UiAbi.UiFilterItem.Size];
        radius.WriteTo(bytes.AsSpan(UiAbi.UiFilterItem.Payload));
        return new(bytes);
    }

    public static UiFilterItem Brightness(float value) => Amount(1, value);
    public static UiFilterItem Contrast(float value) => Amount(2, value);
    public static UiFilterItem Grayscale(float value) => Amount(3, value);
    public static UiFilterItem Opacity(float value) => Amount(4, value);
    public static UiFilterItem Saturate(float value) => Amount(5, value);

    /// <summary>
    /// A blurred, offset copy of the filtered alpha in one colour, drawn beneath it.
    /// <paramref name="blur"/> is a radius, as a box shadow's is; a null
    /// <paramref name="color"/> takes the element's own <c>color</c>.
    /// </summary>
    public static UiFilterItem DropShadow(
        UiLengthPercentage offsetX, UiLengthPercentage offsetY, UiLengthPercentage blur, Vector4? color = null)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(blur.Value);
        byte[] bytes = new byte[UiAbi.UiFilterItem.Size];
        UiStyleWire.UInt(bytes, UiAbi.UiFilterItem.DropShadow);
        Span<byte> shadow = bytes.AsSpan(UiAbi.UiFilterItem.Payload);
        offsetX.WriteTo(shadow[UiAbi.UiDropShadow.@offset_x..]);
        offsetY.WriteTo(shadow[UiAbi.UiDropShadow.@offset_y..]);
        blur.WriteTo(shadow[UiAbi.UiDropShadow.@blur..]);
        if (color is { } value)
            UiStyleWire.Color(shadow[UiAbi.UiDropShadow.@color..], value);
        else
            UiStyleWire.UInt(shadow[UiAbi.UiDropShadow.@current_color..], 1);
        return new(bytes);
    }

    private static UiFilterItem Amount(uint kind, float value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(value);
        byte[] bytes = new byte[UiAbi.UiFilterItem.Size];
        UiStyleWire.UInt(bytes, kind);
        UiStyleWire.Float(bytes.AsSpan(UiAbi.UiFilterItem.Payload), value);
        return new(bytes);
    }

    internal void WriteTo(Span<byte> bytes) => _bytes.AsSpan().CopyTo(bytes);
}

public readonly struct UiTimingFunction
{
    private readonly byte[]? _bytes;
    private UiTimingFunction(byte[] bytes) => _bytes = bytes;
    public static UiTimingFunction Linear => default;
    public static UiTimingFunction Ease => Kind(1);
    public static UiTimingFunction EaseIn => Kind(2);
    public static UiTimingFunction EaseOut => Kind(3);
    public static UiTimingFunction EaseInOut => Kind(4);

    private static UiTimingFunction Kind(uint kind)
    {
        byte[] bytes = new byte[20];
        UiStyleWire.UInt(bytes, kind);
        return new(bytes);
    }

    public static UiTimingFunction CubicBezier(float x1, float y1, float x2, float y2)
    {
        if (x1 < 0 || x1 > 1 || x2 < 0 || x2 > 1)
            throw new ArgumentOutOfRangeException(nameof(x1), "Bezier x coordinates must be in [0, 1].");
        byte[] bytes = new byte[20];
        UiStyleWire.UInt(bytes, 5);
        UiStyleWire.Float(bytes.AsSpan(4), x1);
        UiStyleWire.Float(bytes.AsSpan(8), y1);
        UiStyleWire.Float(bytes.AsSpan(12), x2);
        UiStyleWire.Float(bytes.AsSpan(16), y2);
        return new(bytes);
    }

    public static UiTimingFunction Steps(uint count, UiStepPosition position = UiStepPosition.JumpEnd)
    {
        EnumGuards.ThrowIfUndefined(position, nameof(position));
        if (count == 0 || (position == UiStepPosition.JumpNone && count < 2))
            throw new ArgumentOutOfRangeException(nameof(count));
        byte[] bytes = new byte[20];
        UiStyleWire.UInt(bytes, 6);
        UiStyleWire.UInt(bytes.AsSpan(4), count);
        UiStyleWire.UInt(bytes.AsSpan(8), (uint)position);
        return new(bytes);
    }

    internal void WriteTo(Span<byte> bytes) => _bytes.AsSpan().CopyTo(bytes);
}

public readonly struct UiTrack
{
    private readonly byte[]? _bytes;
    private UiTrack(byte[] bytes) => _bytes = bytes;
    public static UiTrack Auto => default;
    public static UiTrack MinContent => Kind(1);
    public static UiTrack MaxContent => Kind(2);

    private static UiTrack Kind(uint kind)
    {
        byte[] bytes = new byte[32];
        UiStyleWire.UInt(bytes, kind);
        return new(bytes);
    }

    public static UiTrack Length(UiLengthPercentage length) => Size(3, length);
    public static UiTrack FitContent(UiLengthPercentage limit) => Size(6, limit);

    private static UiTrack Size(uint kind, UiLengthPercentage length)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(length.Value);
        byte[] bytes = new byte[32];
        UiStyleWire.UInt(bytes, kind);
        length.WriteTo(bytes.AsSpan(4));
        return new(bytes);
    }

    public static UiTrack Fraction(float value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(value);
        byte[] bytes = new byte[32];
        UiStyleWire.UInt(bytes, 4);
        UiStyleWire.Float(bytes.AsSpan(12), value);
        return new(bytes);
    }

    public static UiTrack MinMax(uint firstChild) => Composite(5, firstChild, 2, 0, 0);

    public static UiTrack Repeat(uint firstChild, uint childCount, uint count)
    {
        ArgumentOutOfRangeException.ThrowIfZero(count);
        ArgumentOutOfRangeException.ThrowIfGreaterThan(count, 10000u);
        if ((ulong)count * childCount > 10000u)
            throw new ArgumentOutOfRangeException(nameof(count));
        return Composite(7, firstChild, childCount, 0, count);
    }

    public static UiTrack AutoFill(uint firstChild, uint childCount) => Composite(7, firstChild, childCount, 1, 0);
    public static UiTrack AutoFit(uint firstChild, uint childCount) => Composite(7, firstChild, childCount, 2, 0);

    private static UiTrack Composite(uint kind, uint firstChild, uint childCount, uint repeatKind, uint count)
    {
        ArgumentOutOfRangeException.ThrowIfZero(childCount);
        if ((ulong)firstChild + childCount > ushort.MaxValue)
            throw new ArgumentOutOfRangeException(nameof(childCount));
        byte[] bytes = new byte[32];
        UiStyleWire.UInt(bytes, kind);
        UiStyleWire.UInt(bytes.AsSpan(16), firstChild);
        UiStyleWire.UInt(bytes.AsSpan(20), childCount);
        UiStyleWire.UInt(bytes.AsSpan(24), repeatKind);
        UiStyleWire.UInt(bytes.AsSpan(28), count);
        return new(bytes);
    }

    internal void WriteTo(Span<byte> bytes) => _bytes.AsSpan().CopyTo(bytes);
}
