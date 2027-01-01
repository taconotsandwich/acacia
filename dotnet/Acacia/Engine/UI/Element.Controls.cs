namespace Acacia.Engine.UI;

public partial class Element
{
    /// <summary>Whether this element carries the HTML <c>hidden</c> attribute.</summary>
    public unsafe bool Hidden
    {
        get
        {
            byte value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_hidden(Canvas, Inner, (IntPtr)(&value));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element hidden state");
            return value != 0;
        }
        set => _ = WriteHidden(value);
    }

    /// <summary>Set <see cref="Hidden"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteHidden(bool value)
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

    /// <summary>Whether this control is disabled.</summary>
    public unsafe bool Disabled
    {
        get
        {
            byte value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_enabled(Canvas, Inner, (IntPtr)(&value));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element disabled state");
            return value == 0;
        }
        set => _ = WriteDisabled(value);
    }

    /// <summary>Set <see cref="Disabled"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteDisabled(bool value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_enabled(
            Canvas,
            Inner,
            (byte)(value ? 0 : 1),
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element disabled state");
        return changed != 0;
    }

    /// <summary>Control value as string.</summary>
    public unsafe string Value
    {
        get =>
            UIDomInterop.ReadString(Inner, "Failed to read UI control value", (outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_element_get_value(Canvas, Inner, outPtr, outCap, outLen)
            );
        set => _ = WriteValue(value);
    }

    /// <summary>Set <see cref="Value"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteValue(string value)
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

    /// <summary>HTML <c>valueAsNumber</c> for numeric, range, or date/time inputs.</summary>
    public unsafe double? ValueAsNumber
    {
        get
        {
            byte hasValue = 0;
            double value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_value_as_number(
                Canvas,
                Inner,
                (IntPtr)(&hasValue),
                (IntPtr)(&value)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI control numeric value");
            return hasValue == 0 ? null : value;
        }
        set => _ = WriteValueAsNumber(value);
    }

    /// <summary>Set <see cref="ValueAsNumber"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteValueAsNumber(double? value)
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

    /// <summary>Whether a two-state control (checkbox/radio) is checked.</summary>
    public unsafe bool Checked
    {
        get
        {
            byte value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_checked(Canvas, Inner, (IntPtr)(&value));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI control checked state");
            return value != 0;
        }
        set => _ = WriteChecked(value);
    }

    /// <summary>Set <see cref="Checked"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteChecked(bool value)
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

    /// <summary>Whether <c>readonly</c> is set on this control.</summary>
    public unsafe bool ReadOnly
    {
        get
        {
            byte value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_read_only(Canvas, Inner, (IntPtr)(&value));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI control read-only state");
            return value != 0;
        }
        set => _ = WriteReadOnly(value);
    }

    /// <summary>Set <see cref="ReadOnly"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteReadOnly(bool value)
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

    /// <summary>HTML <c>inputmode</c> attribute value.</summary>
    public unsafe string InputMode
    {
        get =>
            UIDomInterop.ReadString(Inner, "Failed to read UI control input mode", (outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_element_get_input_mode(Canvas, Inner, outPtr, outCap, outLen)
            );
        set => _ = WriteInputMode(value);
    }

    /// <summary>Set <see cref="InputMode"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteInputMode(string value)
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

    /// <summary>Expanded state (<c>&lt;details&gt;</c> or <c>aria-expanded</c>).</summary>
    public unsafe bool Expanded
    {
        get
        {
            byte value = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_expanded(Canvas, Inner, (IntPtr)(&value));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element expanded state");
            return value != 0;
        }
        set => _ = WriteExpanded(value);
    }

    /// <summary>Set <see cref="Expanded"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteExpanded(bool value)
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

    /// <summary>Selected option/item index, if any.</summary>
    public unsafe long? SelectedIndex
    {
        get
        {
            byte hasValue = 0;
            long index = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_selected_index(
                Canvas,
                Inner,
                (IntPtr)(&hasValue),
                (IntPtr)(&index)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI selected index");
            return hasValue == 0 ? null : index;
        }
        set => _ = WriteSelectedIndex(value);
    }

    /// <summary>Set <see cref="SelectedIndex"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteSelectedIndex(long? value)
    {
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_selected_index(
            Canvas,
            Inner,
            (byte)(value.HasValue ? 1 : 0),
            value ?? 0L,
            (IntPtr)(&changed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI selected index");
        return changed != 0;
    }

    /// <summary>Selected collection/option key, if any.</summary>
    public unsafe UICollectionKey? SelectedKey
    {
        get
        {
            Entity canvas = Canvas;
            Entity inner = Inner;
            byte[]? bytes = UIDomInterop.ReadOptionalBytes(
                inner,
                "Failed to read UI selected key",
                (hasVal, outPtr, outCap, outLen) =>
                    NativeMethods.acacia_ui_element_get_selected_key(canvas, inner, hasVal, outPtr, outCap, outLen)
            );
            return bytes is null ? null : UIValueCodec.DecodeCollectionKey(bytes);
        }
        set => _ = WriteSelectedKey(value);
    }

    /// <summary>Set <see cref="SelectedKey"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteSelectedKey(UICollectionKey? value)
    {
        byte changed = 0;
        if (value is not { } key)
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
        byte[] bytes = UIValueCodec.EncodeCollectionKey(key);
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

    /// <summary>All selected keys on a selectable view or multi-select.</summary>
    public unsafe IReadOnlyList<UICollectionKey> SelectedKeys
    {
        get
        {
            Entity canvas = Canvas;
            Entity inner = Inner;
            byte[] bytes = UIDomInterop.ReadBytes(inner, "Failed to read UI selected keys", (outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_element_get_selected_keys(canvas, inner, outPtr, outCap, outLen)
            );
            return UIValueCodec.DecodeCollectionKeys(bytes);
        }
        set => _ = WriteSelectedKeys(value);
    }

    /// <summary>Set <see cref="SelectedKeys"/>, and say whether that changed it.</summary>
    internal unsafe bool WriteSelectedKeys(IReadOnlyList<UICollectionKey> value)
    {
        byte[] bytes = UIValueCodec.EncodeCollectionKeys(value);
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
    /// Where the selection of a text field starts (anchor) and where its caret is (focus), as positions in
    /// <see cref="Value"/>; <see langword="null"/> for an element that is no text field.
    /// </summary>
    public unsafe (int Anchor, int Focus)? TextSelection
    {
        get
        {
            byte hasValue = 0;
            uint anchor = 0;
            uint focus = 0;
            StatusCode status = NativeMethods.acacia_ui_element_get_text_selection(
                Canvas,
                Inner,
                (IntPtr)(&hasValue),
                (IntPtr)(&anchor),
                (IntPtr)(&focus)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI text selection");
            return hasValue == 0 ? null : (checked((int)anchor), checked((int)focus));
        }
    }

    /// <summary>
    /// Select the text of a text field from <paramref name="anchor"/> to the caret at <paramref name="focus"/>,
    /// positions in <see cref="Value"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">A position is negative.</exception>
    /// <exception cref="UICommandException">
    /// The element is no text field, or a position is past the end of its text or inside a surrogate pair.
    /// </exception>
    public unsafe bool SetTextSelection(int anchor, int focus)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(anchor);
        ArgumentOutOfRangeException.ThrowIfNegative(focus);
        byte changed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_set_text_selection(
            Canvas,
            Inner,
            (uint)anchor,
            (uint)focus,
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

    /// <summary>Whether tree branch <paramref name="key"/> is expanded on a tree view.</summary>
    public unsafe bool GetTreeExpanded(UICollectionKey key)
    {
        byte[] keyBytes = UIValueCodec.EncodeCollectionKey(key);
        byte expanded = 0;
        fixed (byte* ptr = keyBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_get_tree_expanded(
                Canvas,
                Inner,
                (IntPtr)ptr,
                keyBytes.Length,
                (IntPtr)(&expanded)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI tree branch expansion");
        }
        return expanded != 0;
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

    /// <summary>Whether custom CSS state <c>:state(name)</c> is active on this element.</summary>
    public unsafe bool GetState(string name)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        byte active = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_get_state(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&active)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI custom state");
        }
        return active != 0;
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

    /// <summary>
    /// The image this element shows where its image goes, in place of what its
    /// document says it draws, scaled into its box the way any image is;
    /// <see cref="UIImage.Empty"/> once it shows none it was handed.
    /// </summary>
    /// <remarks>
    /// A runtime or render texture is copied once a frame before paint, so the
    /// element shows what the texture held at the end of the frame before and a
    /// canvas can show a texture a camera draws into. A sprite or texture asset
    /// draws once it is loaded. A texture that is missing, failed to load, or is
    /// not Rgba8UnormSrgb with one sample draws nothing and is reported once.
    /// Setting another image replaces the one shown, and
    /// <see cref="UIImage.Empty"/> stops showing it. The element lets go of the
    /// image when its runtime or render texture is disposed and when the canvas
    /// loads its document again.
    /// </remarks>
    /// <exception cref="ArgumentException">
    /// On set: the element is not a live element of its canvas, or something
    /// else already shows an image in it. The element keeps what it showed.
    /// </exception>
    public unsafe UIImage Image
    {
        get
        {
            FfiUIImage image = default;
            StatusCode status = NativeMethods.acacia_ui_element_image_get(Canvas, Inner, (IntPtr)(&image));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI element image");
            return UIImage.FromFfi(image);
        }
        set
        {
            FfiUIImage image = value.ToFfi();
            StatusCode status = NativeMethods.acacia_ui_element_image_set(Canvas, Inner, (IntPtr)(&image));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element image");
        }
    }

    /// <summary>Register a DOM event listener on this element.</summary>
    public unsafe UIListenerId AddEventListener(string eventType, UIListenerOptions options, UIListener listener)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(eventType);
        ArgumentNullException.ThrowIfNull(listener);
        byte[] typeBytes = UIDomInterop.EncodeUtf8(eventType, nameof(eventType));
        ulong callbackHandle = MarshalHelper.AllocTarget(listener);
        ulong listenerId = 0;
        StatusCode status;
        fixed (byte* ptr = typeBytes)
        {
            status = NativeMethods.acacia_ui_element_add_event_listener(
                Canvas,
                Inner,
                (IntPtr)ptr,
                typeBytes.Length,
                (byte)(options.Capture ? 1 : 0),
                (byte)(options.Passive ? 1 : 0),
                (byte)(options.Once ? 1 : 0),
                callbackHandle,
                (IntPtr)(&listenerId)
            );
        }
        if (status != StatusCode.Ok)
        {
            MarshalHelper.Free(callbackHandle);
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to add UI event listener");
        }
        return new UIListenerId(listenerId);
    }

    /// <summary>Remove a previously registered DOM event listener from this element.</summary>
    public unsafe bool RemoveEventListener(UIListenerId listener)
    {
        byte removed = 0;
        StatusCode status = NativeMethods.acacia_ui_element_remove_event_listener(
            Canvas,
            Inner,
            listener.Value,
            (IntPtr)(&removed)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to remove UI event listener");
        return removed != 0;
    }

    /// <summary>
    /// Dispatch a synthetic DOM event on this element, returning <see langword="true"/>
    /// if default action was not canceled.
    /// </summary>
    public unsafe bool DispatchEvent(UIEvent uiEvent)
    {
        ArgumentNullException.ThrowIfNull(uiEvent);
        byte[] bytes = UIEventCodec.Write(uiEvent);
        byte notCanceled = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_dispatch_event(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&notCanceled)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to dispatch UI event");
        }
        return notCanceled != 0;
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

    /// <summary>Toggle this popover element open or closed, returning whether it is open.</summary>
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
}
