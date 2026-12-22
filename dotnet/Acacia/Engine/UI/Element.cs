using System.Numerics;

namespace Acacia.Engine.UI;

/// <summary>A live DOM UI element node scoped to a <see cref="Document"/>.</summary>
public partial class Element : Node
{
    internal readonly Entity Canvas;

    internal Element(Entity entity)
        : base(entity) => Canvas = default;

    internal Element(Entity canvas, Entity entity)
        : base(entity) => Canvas = canvas;

    internal static Element FromWire(ulong bits) => new(new Entity(bits));

    internal static Element? FromOptionalWire(ulong bits) => bits == 0 ? null : new Element(new Entity(bits));

    /// <summary>Underlying ECS entity representing this DOM element.</summary>
    public new Entity Entity => Inner;

    /// <summary>First descendant element matching CSS selector <paramref name="selector"/>.</summary>
    public unsafe Element? QuerySelector(string selector)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(selector, nameof(selector));
        Entity found = default;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_query_selector(
                Canvas,
                Inner,
                (IntPtr)ptr,
                bytes.Length,
                (IntPtr)(&found)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to query descendant UI selector");
        }
        return found.Bits == 0 ? null : new Element(Canvas, found);
    }

    /// <summary>All descendant elements matching CSS selector <paramref name="selector"/> in document order.</summary>
    public unsafe Element[] QuerySelectorAll(string selector)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(selector, nameof(selector));
        fixed (byte* ptr = bytes)
        {
            IntPtr selPtr = (IntPtr)ptr;
            int selLen = bytes.Length;
            Entity canvas = Canvas;
            Entity inner = Inner;
            return UIDomInterop.ReadElements(
                canvas,
                inner,
                "Failed to query descendant UI selector matches",
                (outPtr, outCap, outCount) =>
                    NativeMethods.acacia_ui_element_query_selector_all(
                        canvas,
                        inner,
                        selPtr,
                        selLen,
                        outPtr,
                        outCap,
                        outCount
                    )
            );
        }
    }

    /// <summary>Lowercase element tag name.</summary>
    public string TagName =>
        UIDomInterop.ReadString(Inner, "Failed to read UI element tag name", (outPtr, outCap, outLen) =>
            NativeMethods.acacia_ui_element_tag_name(Canvas, Inner, outPtr, outCap, outLen)
        );

    /// <summary>Element's <c>id</c> (or <c>acacia-id</c>) attribute, or empty string if absent.</summary>
    public new string Id =>
        UIDomInterop.ReadString(Inner, "Failed to read UI element id", (outPtr, outCap, outLen) =>
            NativeMethods.acacia_ui_element_id(Canvas, Inner, outPtr, outCap, outLen)
        );

    /// <summary>
    /// Parent element inside this document, or <see langword="null"/> for the root or detached nodes.
    /// </summary>
    public unsafe Element? ParentElement
    {
        get
        {
            Entity parent = default;
            StatusCode status = NativeMethods.acacia_ui_element_parent_element(Canvas, Inner, (IntPtr)(&parent));
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to read UI parent element");
            return parent.Bits == 0 ? null : new Element(Canvas, parent);
        }
    }

    /// <summary>Text content of this element.</summary>
    public unsafe string TextContent
    {
        get =>
            UIDomInterop.ReadString(Inner, "Failed to read UI element text content", (outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_element_get_text_content(Canvas, Inner, outPtr, outCap, outLen)
            );
        set
        {
            byte[] bytes = UIDomInterop.EncodeUtf8(value, nameof(value));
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
        }
    }

    /// <summary>Read attribute <paramref name="name"/>, or <see langword="null"/> when absent.</summary>
    public unsafe string? GetAttribute(string name)
    {
        byte[] nameBytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        fixed (byte* namePtr = nameBytes)
        {
            IntPtr nPtr = (IntPtr)namePtr;
            int nLen = nameBytes.Length;
            Entity canvas = Canvas;
            Entity inner = Inner;
            return UIDomInterop.ReadOptionalString(
                inner,
                "Failed to read UI element attribute",
                (presentPtr, outPtr, outCap, outLen) =>
                    NativeMethods.acacia_ui_element_get_attribute(
                        canvas,
                        inner,
                        nPtr,
                        nLen,
                        presentPtr,
                        outPtr,
                        outCap,
                        outLen
                    )
            );
        }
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

    /// <summary>Whether attribute <paramref name="name"/> is present on this element.</summary>
    public unsafe bool HasAttribute(string name)
    {
        byte[] nameBytes = UIDomInterop.EncodeUtf8(name, nameof(name));
        byte present = 0;
        fixed (byte* namePtr = nameBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_has_attribute(
                Canvas,
                Inner,
                (IntPtr)namePtr,
                nameBytes.Length,
                (IntPtr)(&present)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to check UI element attribute");
        }
        return present != 0;
    }

    /// <summary>Live token list of this element's CSS classes.</summary>
    public DomTokenList ClassList => new(this);

    /// <summary>Live inline CSS declaration block of this element.</summary>
    public CssStyleDeclaration Style => new(this);

    /// <summary>Whether this element is visible, by the styles of the last UI update.</summary>
    /// <remarks>
    /// It is not when it or an ancestor has <c>display: none</c>, when a collapsed split pane holds it, or
    /// when it is no longer in the document. <c>visibility</c> counts only through
    /// <paramref name="options"/>; opacity, scrolling and what covers the element never do.
    /// </remarks>
    public unsafe bool CheckVisibility(CheckVisibilityOptions options = default)
    {
        byte visible = 0;
        StatusCode status = NativeMethods.acacia_ui_element_check_visibility(
            Canvas,
            Inner,
            options.VisibilityProperty ? (byte)1 : (byte)0,
            (IntPtr)(&visible)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to check UI element visibility");
        return visible != 0;
    }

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
        set
        {
            if (!float.IsFinite(value.X) || !float.IsFinite(value.Y))
                throw new ArgumentException("Scroll offset must be finite.", nameof(value));
            byte changed = 0;
            StatusCode status = NativeMethods.acacia_ui_element_set_scroll_offset(
                Canvas,
                Inner,
                new Vec2 { X = value.X, Y = value.Y },
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, Inner, "Failed to set UI element scroll offset");
        }
    }

    /// <summary>Append <paramref name="child"/> as the last child of this element.</summary>
    public void Append(Element child)
    {
        ArgumentNullException.ThrowIfNull(child);
        StatusCode status = NativeMethods.acacia_ui_element_append(Canvas, Inner, child.Inner);
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to append UI child element");
    }

    /// <summary>Remove this element (and its descendants) from the document and despawn it.</summary>
    public void Remove()
    {
        StatusCode status = NativeMethods.acacia_ui_element_remove(Canvas, Inner);
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to remove UI element");
    }

    /// <summary>
    /// Clone this element (shallow when <paramref name="deep"/> is false, whole subtree when true)
    /// into a detached element owned by the same document.
    /// </summary>
    public unsafe Element CloneNode(bool deep)
    {
        Entity cloned = default;
        StatusCode status = NativeMethods.acacia_ui_element_clone_node(
            Canvas,
            Inner,
            (byte)(deep ? 1 : 0),
            (IntPtr)(&cloned)
        );
        UIDomInterop.ThrowIfFailed(status, Inner, "Failed to clone UI element");
        return new Element(Canvas, cloned);
    }

    public override bool Equals(object? obj) => base.Equals(obj);

    public override int GetHashCode() => base.GetHashCode();

    public static bool operator ==(Element? left, Element? right) => Equals(left, right);

    public static bool operator !=(Element? left, Element? right) => !Equals(left, right);
}
