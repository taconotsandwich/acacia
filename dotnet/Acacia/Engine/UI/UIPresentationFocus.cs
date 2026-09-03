using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>
/// The direction keyboard focus travels in. <see cref="Next"/> and
/// <see cref="Previous"/> walk the elements that can hold focus in authored
/// order and wrap around the ends. The four spatial directions need focus
/// scopes the runtime does not build yet and report that focus did not move.
/// </summary>
public enum UiFocusDirection : uint
{
    /// <summary>The next element in authored order.</summary>
    Next = 0,

    /// <summary>The previous element in authored order.</summary>
    Previous = 1,

    /// <summary>Spatially left.</summary>
    Left = 2,

    /// <summary>Spatially right.</summary>
    Right = 3,

    /// <summary>Spatially up.</summary>
    Up = 4,

    /// <summary>Spatially down.</summary>
    Down = 5,
}

/// <summary>
/// The box an element occupies on its window, in logical window coordinates:
/// the units a window reports a pointer position in, before the display's scale
/// factor turns them into physical pixels. A rectangle and a hit test are in
/// the same space, so a position from one can be compared with the other.
/// </summary>
public readonly record struct UiElementRect(ulong Window, Vector2 Position, Vector2 Size);

/// <summary>
/// Where keyboard focus is, and where elements are.
///
/// Moving focus from here is the move a click makes: the same seat, and the
/// same blur and focus actions on the same stream, so a consumer reading
/// actions cannot tell one from the other.
/// </summary>
public sealed partial class UiPresentation
{
    private const string FocusFailed = "Failed to focus UI presentation element";
    private const string ClearFocusFailed = "Failed to clear UI presentation focus";
    private const string MoveFocusFailed = "Failed to move UI presentation focus";
    private const string ReadElementRectFailed = "Failed to read UI presentation element rect";

    /// <summary>
    /// Seat keyboard focus on the element <paramref name="elementId"/> names.
    /// <paramref name="moved"/> reports whether focus changed: asking for the
    /// focus an element already holds is an answered call that moves nothing.
    /// An element that holds no keyboard focus — a plain element, a disabled
    /// control, one nothing draws — answers <c>false</c>, and focus stays where
    /// it was.
    /// </summary>
    public unsafe bool TryFocus(string elementId, out bool moved)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte changed = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = NativeMethods.acacia_ui_presentation_try_focus(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)(&changed));
        }
        moved = false;
        if (!HandleFacetStatus(status, FocusFailed))
            return false;
        moved = ReadFlag(changed, FocusFailed);
        return true;
    }

    /// <summary>
    /// Take keyboard focus off whatever holds it, reporting whether focus
    /// moved. A document that had none is already clear.
    /// </summary>
    public unsafe bool ClearFocus()
    {
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_presentation_clear_focus(
            _canvas.Inner,
            (nint)(&changed));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(ClearFocusFailed, status));
        return ReadFlag(changed, ClearFocusFailed);
    }

    /// <summary>
    /// Move keyboard focus one step in <paramref name="direction"/>, reporting
    /// whether it moved. A document with one element that can hold focus
    /// reports no move rather than refocusing it, and a spatial direction
    /// reports no move at all until focus scopes exist.
    /// </summary>
    public unsafe bool MoveFocus(UiFocusDirection direction)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_presentation_move_focus(
            _canvas.Inner,
            (uint)direction,
            (nint)(&changed));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(MoveFocusFailed, status));
        return ReadFlag(changed, MoveFocusFailed);
    }

    /// <summary>
    /// Read the box <paramref name="elementId"/> occupies on its window. An
    /// element nothing draws has an empty box where the layout left it, which
    /// is an answer; one the layout has placed nowhere at all — a document no
    /// pass has laid out, a canvas drawn in the world rather than on a window —
    /// answers <c>false</c>.
    /// </summary>
    public unsafe bool TryGetElementRect(string elementId, out UiElementRect rect)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        ulong window = 0;
        float x = 0;
        float y = 0;
        float width = 0;
        float height = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = NativeMethods.acacia_ui_presentation_get_element_rect(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)(&window),
                (nint)(&x),
                (nint)(&y),
                (nint)(&width),
                (nint)(&height));
        }
        rect = default;
        if (!HandleFacetStatus(status, ReadElementRectFailed))
            return false;
        rect = new UiElementRect(window, new Vector2(x, y), new Vector2(width, height));
        return true;
    }
}
