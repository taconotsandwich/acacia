namespace Acacia.Engine.UI;

/// <summary>
/// Where an element comes to rest inside the box that scrolled to show it.
/// <see cref="Nearest"/> is the one that reads where the box already is: it
/// moves as little as it can, and moves nothing at all when the element is
/// already shown.
/// </summary>
public enum UiScrollAlignment : uint
{
    /// <summary>Against the start edge of the viewport.</summary>
    Start = 0,

    /// <summary>Centered in the viewport.</summary>
    Center = 1,

    /// <summary>Against the end edge of the viewport.</summary>
    End = 2,

    /// <summary>The nearer edge, scrolling as little as possible.</summary>
    Nearest = 3,
}

/// <summary>
/// Bringing an element into sight.
///
/// An element is out of sight because of the boxes above it, so it is brought
/// back by those boxes: the nearest one that scrolls puts the element where it
/// was asked to, and each box further out does the same for the box that just
/// moved. Every box that moves publishes the same scroll action a wheel does.
/// </summary>
public sealed partial class UiPresentation
{
    private const string ScrollIntoViewFailed = "Failed to scroll UI presentation element into view";

    /// <summary>
    /// Scroll the boxes above <paramref name="elementId"/> until the element is
    /// shown. <paramref name="block"/> is where it comes to rest down the page
    /// and <paramref name="inline"/> where it comes to rest across it.
    /// <paramref name="moved"/> reports whether any box actually scrolled: an
    /// element already shown under <see cref="UiScrollAlignment.Nearest"/>, or
    /// one in a document nothing scrolls, is an answered call that moves
    /// nothing. An element this canvas does not have answers <c>false</c>.
    /// </summary>
    public unsafe bool TryScrollIntoView(
        string elementId,
        UiScrollAlignment block,
        UiScrollAlignment inline,
        out bool moved)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EnumGuards.ThrowIfUndefined(block, nameof(block));
        EnumGuards.ThrowIfUndefined(inline, nameof(inline));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte changed = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = NativeMethods.acacia_ui_presentation_scroll_into_view(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (uint)block,
                (uint)inline,
                (nint)(&changed));
        }
        moved = false;
        if (!HandleFacetStatus(status, ScrollIntoViewFailed))
            return false;
        moved = ReadFlag(changed, ScrollIntoViewFailed);
        return true;
    }
}
