using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.UI;

/// <summary>What one item of a <c>ui-draw</c> element's draw list paints.</summary>
public enum UiDrawKind : uint
{
    /// <summary>An SVG path, filled and then stroked.</summary>
    Path,
    /// <summary>A rectangle, filled and then stroked.</summary>
    Rect,
    /// <summary>A run of text in the fill colour.</summary>
    Text,
}

/// <summary>
/// One item a script draws into a <c>ui-draw</c> element, in the element's own
/// pixels from the top left of its border box. Colours are straight-alpha sRGB,
/// as a style colour is.
/// </summary>
/// <param name="Kind">What the item paints.</param>
/// <param name="Bounds">Left, top, width and height. A path is offset by the
/// left and top and reads no size; text starts its first line at the left and
/// top and wraps at the width when it is positive.</param>
/// <param name="Fill">The colour inside a shape, and the colour of text.</param>
/// <param name="Stroke">The colour of a shape's stroke.</param>
/// <param name="StrokeWidth">The stroke's width; zero strokes nothing.</param>
/// <param name="FontSize">The size text is set in.</param>
/// <param name="Data">A path's SVG path data, or the text of a text item.</param>
/// <param name="FillRule">How a path decides its inside.</param>
public readonly record struct UiDrawItem(
    UiDrawKind Kind,
    Vector4 Bounds,
    Color Fill,
    Color Stroke,
    float StrokeWidth,
    float FontSize,
    string Data,
    UiFillRule FillRule = UiFillRule.NonZero)
{
    /// <summary>SVG path data placed at <paramref name="origin"/>, filled and then stroked.</summary>
    public static UiDrawItem Path(
        string data,
        Vector2 origin,
        Color fill,
        Color stroke = default,
        float strokeWidth = 0,
        UiFillRule fillRule = UiFillRule.NonZero) =>
        new(UiDrawKind.Path, new Vector4(origin, 0, 0), fill, stroke, strokeWidth, 0, data, fillRule);

    /// <summary>A rectangle of <paramref name="bounds"/>, filled and then stroked.</summary>
    public static UiDrawItem Rect(Vector4 bounds, Color fill, Color stroke = default, float strokeWidth = 0) =>
        new(UiDrawKind.Rect, bounds, fill, stroke, strokeWidth, 0, string.Empty);

    /// <summary>
    /// <paramref name="text"/> set at <paramref name="fontSize"/> in the element's font, its first
    /// line at <paramref name="origin"/>, wrapping at <paramref name="wrapWidth"/> when it is positive.
    /// </summary>
    public static UiDrawItem Text(string text, Vector2 origin, float fontSize, Color color, float wrapWidth = 0) =>
        new(UiDrawKind.Text, new Vector4(origin.X, origin.Y, wrapWidth, 0), color, default, 0, fontSize, text);

    internal void Write(UiMessageBuilder builder, Span<byte> target, int offset)
    {
        UiMessageBuilder.U32(target, offset + UiAbi.UiDrawRecord.kind, (uint)Kind);
        UiMessageBuilder.U32(target, offset + UiAbi.UiDrawRecord.fill_rule, (uint)FillRule);
        Vector(target, offset + UiAbi.UiDrawRecord.bounds, Bounds);
        WriteColor(target, offset + UiAbi.UiDrawRecord.fill, Fill);
        WriteColor(target, offset + UiAbi.UiDrawRecord.stroke, Stroke);
        UiMessageBuilder.F32(target, offset + UiAbi.UiDrawRecord.stroke_width, StrokeWidth);
        UiMessageBuilder.F32(target, offset + UiAbi.UiDrawRecord.font_size, FontSize);
        builder.Text(target, offset + UiAbi.UiDrawRecord.data, Data ?? string.Empty);
    }

    private static void WriteColor(Span<byte> target, int offset, Color value)
    {
        UiMessageBuilder.F32(target, offset, value.R);
        UiMessageBuilder.F32(target, offset + 4, value.G);
        UiMessageBuilder.F32(target, offset + 8, value.B);
        UiMessageBuilder.F32(target, offset + 12, value.A);
    }

    private static void Vector(Span<byte> target, int offset, Vector4 value)
    {
        UiMessageBuilder.F32(target, offset, value.X);
        UiMessageBuilder.F32(target, offset + 4, value.Y);
        UiMessageBuilder.F32(target, offset + 8, value.Z);
        UiMessageBuilder.F32(target, offset + 12, value.W);
    }
}

public sealed partial class UiPresentation
{
    /// <summary>
    /// Replace everything the <c>ui-draw</c> element <paramref name="element"/> draws with
    /// <paramref name="items"/>. Shapes paint in order and text paints over them; the element keeps
    /// the list until the next replacement, and an empty list draws nothing.
    /// </summary>
    public bool ReplaceDrawList(UiElementId element, IReadOnlyList<UiDrawItem> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        return Call(UiAbi.UiPresentationCommand.ReplaceDrawList, UiAbi.UiCommandDrawList.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandDrawList.element, element);
            byte[] records = new byte[checked(items.Count * UiAbi.UiDrawRecord.Size)];
            for (int i = 0; i < items.Count; i++) items[i].Write(b, records, i * UiAbi.UiDrawRecord.Size);
            UiMessageBuilder.U32(a, UiAbi.UiCommandDrawList.records, b.Push(records, UiAbi.UiDrawRecord.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandDrawList.records + 4, (uint)items.Count);
        }).Success;
    }
}
