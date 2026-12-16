namespace Acacia.Engine.UI;

/// <summary>What one item of a <c>canvas</c> element's draw list paints.</summary>
internal enum UIDrawKind : uint
{
    /// <summary>An SVG path, filled and then stroked.</summary>
    Path,

    /// <summary>A rectangle, filled and then stroked.</summary>
    Rect,

    /// <summary>A run of text in the fill colour.</summary>
    Text,
}
