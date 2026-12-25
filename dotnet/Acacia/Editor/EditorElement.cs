using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// Thin DOM element handle scoped to an <see cref="EditorDocument"/> on the editor session thread.
/// Exposes only the geometry reads and writes the session mount serves.
/// </summary>
public sealed class EditorElement : IEquatable<EditorElement>
{
    internal readonly Entity Canvas;
    internal readonly Entity Inner;

    internal EditorElement(Entity canvas, Entity entity)
    {
        Canvas = canvas;
        Inner = entity;
    }

    /// <summary>Underlying ECS entity representing this DOM element.</summary>
    public Entity Entity => Inner;

    /// <summary>Live token list of this element's CSS classes.</summary>
    public EditorClassList ClassList => new(this);

    /// <summary>Live inline CSS declaration block of this element.</summary>
    public EditorStyleDeclaration Style => new(this);

    /// <summary>Bounding rectangle in logical window coordinates.</summary>
    public unsafe DomRect GetBoundingClientRect()
    {
        FfiDomRect rect = default;
        StatusCode status = NativeMethods.acacia_ui_element_get_bounding_client_rect(Canvas, Inner, (IntPtr)(&rect));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element bounding rect");
        return new DomRect(rect.X, rect.Y, rect.Width, rect.Height);
    }

    /// <summary>Scroll offset (x, y) in logical pixels.</summary>
    public unsafe Vector2 ScrollOffset
    {
        get
        {
            Vec2 offset = default;
            StatusCode status = NativeMethods.acacia_ui_element_get_scroll_offset(Canvas, Inner, (IntPtr)(&offset));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element scroll offset");
            return new Vector2(offset.X, offset.Y);
        }
    }

    /// <summary>Set scroll offset (x, y) in logical pixels.</summary>
    public unsafe bool SetScrollOffset(Vector2 offset)
    {
        if (!float.IsFinite(offset.X) || !float.IsFinite(offset.Y))
            throw new ArgumentException("Scroll offset must be finite.", nameof(offset));
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_scroll_offset(
            Canvas,
            Inner,
            new Vec2 { X = offset.X, Y = offset.Y },
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element scroll offset");
        return changed != 0;
    }

    /// <summary>Replace the text content of this element.</summary>
    public unsafe bool SetTextContent(string text)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(text, nameof(text));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_text_content(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element text content");
        }
        return changed != 0;
    }

    /// <summary>Write attribute <paramref name="name"/> to <paramref name="value"/>.</summary>
    public unsafe bool SetAttribute(string name, string value)
    {
        byte[] nameBytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        byte[] valBytes = UIDomInterop.EncodeUtf8(value, nameof(value));
        byte changed = 0;
        fixed (byte* namePtr = nameBytes)
        fixed (byte* valPtr = valBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_attribute(
                Canvas,
                Inner,
                (IntPtr)namePtr,
                nameBytes.Length,
                (IntPtr)valPtr,
                valBytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element attribute");
        }
        return changed != 0;
    }

    /// <summary>Remove attribute <paramref name="name"/>.</summary>
    public unsafe bool RemoveAttribute(string name)
    {
        byte[] nameBytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        byte changed = 0;
        fixed (byte* namePtr = nameBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_remove_attribute(
                Canvas,
                Inner,
                (IntPtr)namePtr,
                nameBytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to remove UI element attribute");
        }
        return changed != 0;
    }

    /// <summary>Set or clear the HTML <c>hidden</c> attribute.</summary>
    public unsafe bool SetHidden(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_hidden(
            Canvas,
            Inner,
            (byte)(value ? 1 : 0),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element hidden state");
        return changed != 0;
    }

    /// <summary>Set whether this control is enabled.</summary>
    public unsafe bool SetEnabled(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_enabled(
            Canvas,
            Inner,
            (byte)(value ? 1 : 0),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element enabled state");
        return changed != 0;
    }

    /// <summary>Set whether this control is disabled.</summary>
    public bool SetDisabled(bool value) => SetEnabled(!value);

    /// <summary>Write string control value.</summary>
    public unsafe bool SetValue(string value)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(value, nameof(value));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_value(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI control value");
        }
        return changed != 0;
    }

    /// <summary>Write or clear HTML <c>valueAsNumber</c> for numeric, range, or date/time inputs.</summary>
    public unsafe bool SetValueAsNumber(double? value)
    {
        if (value is double d && !double.IsFinite(d))
            throw new ArgumentException("ValueAsNumber must be finite.", nameof(value));
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_value_as_number(
            Canvas,
            Inner,
            (byte)(value.HasValue ? 1 : 0),
            value ?? 0.0,
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI control numeric value");
        return changed != 0;
    }

    /// <summary>Set checked state on a two-state control (checkbox/radio).</summary>
    public unsafe bool SetChecked(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_checked(
            Canvas,
            Inner,
            (byte)(value ? 1 : 0),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI control checked state");
        return changed != 0;
    }

    /// <summary>Set or clear <c>readonly</c> on this control.</summary>
    public unsafe bool SetReadOnly(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_read_only(
            Canvas,
            Inner,
            (byte)(value ? 1 : 0),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI control read-only state");
        return changed != 0;
    }

    /// <summary>Write HTML <c>inputmode</c> attribute value.</summary>
    public unsafe bool SetInputMode(string value)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(value, nameof(value));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_input_mode(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI control input mode");
        }
        return changed != 0;
    }

    /// <summary>Set expanded state (<c>&lt;details&gt;</c> or <c>aria-expanded</c>).</summary>
    public unsafe bool SetExpanded(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_expanded(
            Canvas,
            Inner,
            (byte)(value ? 1 : 0),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element expanded state");
        return changed != 0;
    }

    /// <summary>Set or clear selected option/item index.</summary>
    public unsafe bool SetSelectedIndex(long? index)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_selected_index(
            Canvas,
            Inner,
            (byte)(index.HasValue ? 1 : 0),
            index ?? 0L,
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI selected index");
        return changed != 0;
    }

    /// <summary>Set or clear single selected collection/option key.</summary>
    public unsafe bool SetSelectedKey(UICollectionKey? key)
    {
        byte changed = 0;
        if (key is not { } value)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_selected_key(
                Canvas,
                Inner,
                0,
                IntPtr.Zero,
                0,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to clear UI selected key");
            return changed != 0;
        }

        byte[] bytes = UIValueCodec.EncodeCollectionKey(value);
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_selected_key(
                Canvas,
                Inner,
                1,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI selected key");
        }
        return changed != 0;
    }

    /// <summary>Replace selected keys on a selectable view or multi-select.</summary>
    public unsafe bool SetSelectedKeys(IReadOnlyList<UICollectionKey> keys)
    {
        byte[] bytes = UIValueCodec.EncodeCollectionKeys(keys);
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_selected_keys(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI selected keys");
        }
        return changed != 0;
    }

    /// <summary>
    /// Set text field selection (<paramref name="anchor"/>, <paramref name="focus"/>) UTF-8 byte offsets.
    /// </summary>
    public unsafe bool SetTextSelection(uint anchor, uint focus)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_text_selection(
            Canvas,
            Inner,
            anchor,
            focus,
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI text selection");
        return changed != 0;
    }

    /// <summary>Replace the current text selection in a text control with <paramref name="text"/>.</summary>
    public unsafe bool ReplaceSelection(string text)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(text, nameof(text));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_replace_selection(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to replace UI text selection");
        }
        return changed != 0;
    }

    /// <summary>Replace styled text ranges on this element.</summary>
    public unsafe bool SetTextRanges(ReadOnlySpan<UITextRange> ranges)
    {
        byte[] bytes = UIValueCodec.EncodeTextRanges(ranges);
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_text_ranges(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI text ranges");
        }
        return changed != 0;
    }

    /// <summary>Expand or collapse tree branch <paramref name="key"/> on a tree view.</summary>
    public unsafe bool SetTreeExpanded(UICollectionKey key, bool expanded)
    {
        byte[] keyBytes = UIValueCodec.EncodeCollectionKey(key);
        byte changed = 0;
        fixed (byte* ptr = keyBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_tree_expanded(
                Canvas,
                Inner,
                (IntPtr)ptr,
                keyBytes.Length,
                (byte)(expanded ? 1 : 0),
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI tree branch expansion");
        }
        return changed != 0;
    }

    /// <summary>Set or clear custom CSS state <c>:state(name)</c> on this element.</summary>
    public unsafe bool SetState(string name, bool enabled)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_set_state(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (byte)(enabled ? 1 : 0),
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI custom state");
        }
        return changed != 0;
    }

    /// <summary>Replace the draw list of a <c>&lt;canvas&gt;</c> element.</summary>
    public unsafe bool ReplaceDrawList(ReadOnlySpan<UIDrawItem> items)
    {
        byte[] bytes = UIValueCodec.EncodeDrawItems(items);
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_draw_replace(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to replace UI draw list");
        }
        return changed != 0;
    }

    /// <summary>Set the image this element shows, or <see cref="UIImage.Empty"/> to clear it.</summary>
    public unsafe void SetImage(UIImage image)
    {
        FfiUIImage ffi = image.ToFfi();
        StatusCode status = NativeMethods.acacia_ui_element_image_set(Canvas, Inner, (IntPtr)(&ffi));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element image");
    }

    /// <summary>Move keyboard focus to this element.</summary>
    public unsafe bool Focus()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_focus(Canvas, Inner, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to focus UI element");
        return changed != 0;
    }

    /// <summary>Remove keyboard focus if this element currently holds it.</summary>
    public unsafe bool Blur()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_blur(Canvas, Inner, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to blur UI element");
        return changed != 0;
    }

    /// <summary>Open this <c>&lt;dialog&gt;</c> element modally.</summary>
    public unsafe bool ShowModal()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_show_modal(Canvas, Inner, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to show UI modal dialog");
        return changed != 0;
    }

    /// <summary>Close this <c>&lt;dialog&gt;</c> or popup element.</summary>
    public unsafe bool Close()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_close(Canvas, Inner, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to close UI popup or dialog");
        return changed != 0;
    }

    /// <summary>Show this popover element.</summary>
    public unsafe bool ShowPopover()
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_show_popover(Canvas, Inner, (IntPtr)(&changed));
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to show UI popover");
        return changed != 0;
    }

    /// <summary>Hide this popover element.</summary>
    public bool HidePopover() => Close();

    /// <summary>Toggle this popover element open or closed.</summary>
    public unsafe bool TogglePopover(bool? force = null)
    {
        byte open = 0;
        StatusCode status = NativeMethods.acacia_ui_element_toggle_popover(
            Canvas,
            Inner,
            (byte)(force.HasValue ? 1 : 0),
            (byte)(force == true ? 1 : 0),
            (IntPtr)(&open)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to toggle UI popover");
        return open != 0;
    }

    /// <summary>Scroll this element into view inside its scroll ancestors.</summary>
    public unsafe bool ScrollIntoView(
        UIScrollAlignment block = UIScrollAlignment.Nearest,
        UIScrollAlignment inline = UIScrollAlignment.Nearest
    )
    {
        EnumGuards.ThrowIfUndefined(block, nameof(block));
        EnumGuards.ThrowIfUndefined(inline, nameof(inline));
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_scroll_into_view(
            Canvas,
            Inner,
            (uint)block,
            (uint)inline,
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to scroll UI element into view");
        return changed != 0;
    }

    public bool Equals(EditorElement? other) =>
        other is not null && Canvas == other.Canvas && Inner == other.Inner;

    public override bool Equals(object? obj) => obj is EditorElement other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Canvas, Inner);

    public static bool operator ==(EditorElement? left, EditorElement? right) => Equals(left, right);

    public static bool operator !=(EditorElement? left, EditorElement? right) => !Equals(left, right);
}
