namespace Acacia.Engine.UI;

public readonly partial struct UiPropertyValue
{
    public static UiPropertyValue LinearGradient(float radians, ReadOnlySpan<UiGradientStop> stops)
    {
        byte[] payload = GradientPayload(stops.Length);
        UiStyleWire.Float(payload.AsSpan(4), radians);
        return Gradient(payload, stops);
    }

    public static UiPropertyValue RadialGradient(UiRadialGradientShape shape, UiPosition2 center,
        ReadOnlySpan<UiGradientStop> stops)
    {
        EnumGuards.ThrowIfUndefined(shape, nameof(shape));
        byte[] payload = GradientPayload(stops.Length);
        UiStyleWire.UInt(payload, 1);
        UiStyleWire.UInt(payload.AsSpan(4), (uint)shape);
        center.WriteTo(payload.AsSpan(8));
        return Gradient(payload, stops);
    }

    /// <summary>A conic gradient turning clockwise from <paramref name="fromRadians"/>
    /// around <paramref name="center"/>; stop positions are percentages of a turn.</summary>
    public static UiPropertyValue ConicGradient(float fromRadians, UiPosition2 center,
        ReadOnlySpan<UiGradientStop> stops)
    {
        byte[] payload = GradientPayload(stops.Length);
        UiStyleWire.UInt(payload, 2);
        UiStyleWire.Float(payload.AsSpan(4), fromRadians);
        center.WriteTo(payload.AsSpan(8));
        return Gradient(payload, stops);
    }

    private static byte[] GradientPayload(int count)
    {
        if (count < 2)
            throw new ArgumentOutOfRangeException(nameof(count), "A gradient needs at least two stops.");
        byte[] payload = new byte[32];
        Reference(payload.AsSpan(24), 0, count);
        return payload;
    }

    private static UiPropertyValue Gradient(byte[] payload, ReadOnlySpan<UiGradientStop> stops) =>
        new(UiPropertyValueKind.Gradient, payload,
            EncodeList(stops, 32, static (value, bytes) => value.WriteTo(bytes)));

    public static UiPropertyValue NoClip => new(UiPropertyValueKind.ClipPath, new byte[100]);

    public static UiPropertyValue ClipInset(UiEdgeSizes edges, UiCornerRadii radii = default)
    {
        byte[] payload = ClipPayload(1);
        edges.WriteTo(payload.AsSpan(4));
        radii.WriteTo(payload.AsSpan(36));
        return new(UiPropertyValueKind.ClipPath, payload);
    }

    public static UiPropertyValue ClipCircle(UiLengthPercentage radius, UiPosition2 center)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(radius.Value);
        byte[] payload = ClipPayload(2);
        radius.WriteTo(payload.AsSpan(4));
        center.WriteTo(payload.AsSpan(12));
        return new(UiPropertyValueKind.ClipPath, payload);
    }

    public static UiPropertyValue ClipEllipse(UiPosition2 radii, UiPosition2 center)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(radii.X.Value);
        ArgumentOutOfRangeException.ThrowIfNegative(radii.Y.Value);
        byte[] payload = ClipPayload(3);
        radii.WriteTo(payload.AsSpan(4));
        center.WriteTo(payload.AsSpan(20));
        return new(UiPropertyValueKind.ClipPath, payload);
    }

    public static UiPropertyValue ClipPolygon(ReadOnlySpan<UiPosition2> points, UiFillRule fillRule = UiFillRule.NonZero)
    {
        EnumGuards.ThrowIfUndefined(fillRule, nameof(fillRule));
        if (points.Length < 3)
            throw new ArgumentOutOfRangeException(nameof(points), "A polygon needs at least three points.");
        byte[] payload = ClipPayload(4);
        Reference(payload.AsSpan(4), 0, points.Length);
        UiStyleWire.UInt(payload.AsSpan(12), (uint)fillRule);
        return new(UiPropertyValueKind.ClipPath, payload,
            EncodeList(points, 16, static (value, bytes) => value.WriteTo(bytes)));
    }

    private static byte[] ClipPayload(uint kind)
    {
        byte[] payload = new byte[100];
        UiStyleWire.UInt(payload, kind);
        return payload;
    }
}
