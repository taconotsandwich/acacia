using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.UI;

/// <summary>What one item of a <c>canvas</c> element's draw list paints.</summary>
public enum UIDrawKind : uint
{
    /// <summary>An SVG path, filled and then stroked.</summary>
    Path,
    /// <summary>A rectangle, filled and then stroked.</summary>
    Rect,
    /// <summary>A run of text in the fill colour.</summary>
    Text,
}

/// <summary>
/// One item a script draws into a <c>canvas</c> element, in the element's own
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
public readonly record struct UIDrawItem(
    UIDrawKind Kind,
    Vector4 Bounds,
    Color Fill,
    Color Stroke,
    float StrokeWidth,
    float FontSize,
    string Data,
    UIFillRule FillRule = UIFillRule.NonZero)
{
    /// <summary>SVG path data placed at <paramref name="origin"/>, filled and then stroked.</summary>
    public static UIDrawItem Path(
        string data,
        Vector2 origin,
        Color fill,
        Color stroke = default,
        float strokeWidth = 0,
        UIFillRule fillRule = UIFillRule.NonZero) =>
        new(UIDrawKind.Path, new Vector4(origin, 0, 0), fill, stroke, strokeWidth, 0, data, fillRule);

    /// <summary>A rectangle of <paramref name="bounds"/>, filled and then stroked.</summary>
    public static UIDrawItem Rect(Vector4 bounds, Color fill, Color stroke = default, float strokeWidth = 0) =>
        new(UIDrawKind.Rect, bounds, fill, stroke, strokeWidth, 0, string.Empty);

    /// <summary>
    /// <paramref name="text"/> set at <paramref name="fontSize"/> in the element's font, its first
    /// line at <paramref name="origin"/>, wrapping at <paramref name="wrapWidth"/> when it is positive.
    /// </summary>
    public static UIDrawItem Text(string text, Vector2 origin, float fontSize, Color color, float wrapWidth = 0) =>
        new(UIDrawKind.Text, new Vector4(origin.X, origin.Y, wrapWidth, 0), color, default, 0, fontSize, text);

    internal void Write(UIMessageBuilder builder, Span<byte> target, int offset)
    {
        UIMessageBuilder.U32(target, offset + UIAbi.UIDrawRecord.kind, (uint)Kind);
        UIMessageBuilder.U32(target, offset + UIAbi.UIDrawRecord.fill_rule, (uint)FillRule);
        Vector(target, offset + UIAbi.UIDrawRecord.bounds, Bounds);
        WriteColor(target, offset + UIAbi.UIDrawRecord.fill, Fill);
        WriteColor(target, offset + UIAbi.UIDrawRecord.stroke, Stroke);
        UIMessageBuilder.F32(target, offset + UIAbi.UIDrawRecord.stroke_width, StrokeWidth);
        UIMessageBuilder.F32(target, offset + UIAbi.UIDrawRecord.font_size, FontSize);
        builder.Text(target, offset + UIAbi.UIDrawRecord.data, Data ?? string.Empty);
    }

    private static void WriteColor(Span<byte> target, int offset, Color value)
    {
        UIMessageBuilder.F32(target, offset, value.R);
        UIMessageBuilder.F32(target, offset + 4, value.G);
        UIMessageBuilder.F32(target, offset + 8, value.B);
        UIMessageBuilder.F32(target, offset + 12, value.A);
    }

    private static void Vector(Span<byte> target, int offset, Vector4 value)
    {
        UIMessageBuilder.F32(target, offset, value.X);
        UIMessageBuilder.F32(target, offset + 4, value.Y);
        UIMessageBuilder.F32(target, offset + 8, value.Z);
        UIMessageBuilder.F32(target, offset + 12, value.W);
    }
}

public sealed partial class UIPresentation
{
    /// <summary>
    /// Replace everything the <c>canvas</c> element <paramref name="element"/> draws with
    /// <paramref name="items"/>. Shapes paint in order and text paints over them; the element keeps
    /// the list until the next replacement, and an empty list draws nothing.
    /// </summary>
    public bool ReplaceDrawList(UIElementId element, IReadOnlyList<UIDrawItem> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        return Call(UIAbi.UIPresentationCommand.ReplaceDrawList, UIAbi.UICommandDrawList.Size, (b, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandDrawList.element, element);
            byte[] records = new byte[checked(items.Count * UIAbi.UIDrawRecord.Size)];
            for (int i = 0; i < items.Count; i++) items[i].Write(b, records, i * UIAbi.UIDrawRecord.Size);
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records, b.Push(records, UIAbi.UIDrawRecord.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records + 4, (uint)items.Count);
        }).Success;
    }
}
