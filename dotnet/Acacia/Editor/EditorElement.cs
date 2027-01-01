using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>
/// Thin DOM element handle scoped to an <see cref="EditorDocument"/> on the editor session thread.
/// Exposes only the geometry reads and writes the session mount serves. A write returns whether
/// the editor took it to apply this frame, which a repeat of the current value is too.
/// </summary>
public sealed class EditorElement : IEquatable<EditorElement>
{
    private readonly EditorDocument _document;
    private readonly Element _inner;

    internal EditorElement(EditorDocument document, Element inner)
    {
        _document = document;
        _inner = inner;
    }

    internal Element Current()
    {
        _document.EnsureCurrent();
        return _inner;
    }

    /// <summary>Underlying ECS entity representing this DOM element.</summary>
    public Entity Entity => _inner.Entity;

    /// <summary>Live token list of this element's CSS classes.</summary>
    public EditorClassList ClassList => new(this);

    /// <summary>Live inline CSS declaration block of this element.</summary>
    public EditorStyleDeclaration Style => new(this);

    /// <summary>Bounding rectangle in logical window coordinates.</summary>
    public DomRect GetBoundingClientRect() => Current().GetBoundingClientRect();

    /// <summary>Scroll offset (x, y) in logical pixels.</summary>
    public Vector2 ScrollOffset => Current().ScrollOffset;

    /// <summary>Set scroll offset (x, y) in logical pixels.</summary>
    public bool SetScrollOffset(Vector2 offset) => Current().WriteScrollOffset(offset);

    /// <summary>Replace the text content of this element.</summary>
    public bool SetTextContent(string text) => Current().WriteTextContent(text);

    /// <summary>Write attribute <paramref name="name"/> to <paramref name="value"/>.</summary>
    public bool SetAttribute(string name, string value) => Current().SetAttribute(name, value);

    /// <summary>Remove attribute <paramref name="name"/>.</summary>
    public bool RemoveAttribute(string name) => Current().RemoveAttribute(name);

    /// <summary>Set or clear the HTML <c>hidden</c> attribute.</summary>
    public bool SetHidden(bool value) => Current().WriteHidden(value);

    /// <summary>Set whether this control is disabled.</summary>
    public bool SetDisabled(bool value) => Current().WriteDisabled(value);

    /// <summary>Write string control value.</summary>
    public bool SetValue(string value) => Current().WriteValue(value);

    /// <summary>Write or clear HTML <c>valueAsNumber</c> for numeric, range, or date/time inputs.</summary>
    public bool SetValueAsNumber(double? value) => Current().WriteValueAsNumber(value);

    /// <summary>Set checked state on a two-state control (checkbox/radio).</summary>
    public bool SetChecked(bool value) => Current().WriteChecked(value);

    /// <summary>Set or clear <c>readonly</c> on this control.</summary>
    public bool SetReadOnly(bool value) => Current().WriteReadOnly(value);

    /// <summary>Write HTML <c>inputmode</c> attribute value.</summary>
    public bool SetInputMode(string value) => Current().WriteInputMode(value);

    /// <summary>Set expanded state (<c>&lt;details&gt;</c> or <c>aria-expanded</c>).</summary>
    public bool SetExpanded(bool value) => Current().WriteExpanded(value);

    /// <summary>Set or clear selected option/item index.</summary>
    public bool SetSelectedIndex(long? index) => Current().WriteSelectedIndex(index);

    /// <summary>Set or clear single selected collection/option key.</summary>
    public bool SetSelectedKey(UICollectionKey? key) => Current().WriteSelectedKey(key);

    /// <summary>Replace selected keys on a selectable view or multi-select.</summary>
    public bool SetSelectedKeys(IReadOnlyList<UICollectionKey> keys) => Current().WriteSelectedKeys(keys);

    /// <summary>
    /// Select the text of a text field from <paramref name="anchor"/> to the caret at <paramref name="focus"/>,
    /// positions in its value.
    /// </summary>
    public bool SetTextSelection(int anchor, int focus) => Current().SetTextSelection(anchor, focus);

    /// <summary>Replace the current text selection in a text control with <paramref name="text"/>.</summary>
    public bool ReplaceSelection(string text) => Current().ReplaceSelection(text);

    /// <summary>Replace styled text ranges on this element.</summary>
    public bool SetTextRanges(ReadOnlySpan<UITextRange> ranges) => Current().SetTextRanges(ranges);

    /// <summary>Expand or collapse tree branch <paramref name="key"/> on a tree view.</summary>
    public bool SetTreeExpanded(UICollectionKey key, bool expanded) => Current().SetTreeExpanded(key, expanded);

    /// <summary>Set or clear custom CSS state <c>:state(name)</c> on this element.</summary>
    public bool SetState(string name, bool enabled) => Current().SetState(name, enabled);

    /// <summary>Replace the draw list of a <c>&lt;canvas&gt;</c> element.</summary>
    public bool ReplaceDrawList(ReadOnlySpan<UIDrawItem> items) => Current().ReplaceDrawList(items);

    /// <summary>Set the image this element shows, or <see cref="UIImage.Empty"/> to clear it.</summary>
    public void SetImage(UIImage image) => Current().Image = image;

    /// <summary>
    /// Set the CPU-side RGBA8 image this element shows, or <c>null</c> to clear it.
    /// Shares the element's image slot with <see cref="SetImage(UIImage)"/>; whichever call ran last wins.
    /// </summary>
    public void SetImage(EditorImage? image)
    {
        var element = Current();
        EditorApi.Invoke(
            RouteIds.EDITOR_WINDOW_UI_SET_ELEMENT_IMAGE,
            EditorApi.Arg("canvas", _document.Canvas.Bits),
            EditorApi.Arg("element", element.Entity.Bits),
            EditorApi.Arg("image", image)
        );
    }

    /// <summary>Move keyboard focus to this element.</summary>
    public bool Focus() => Current().Focus();

    /// <summary>Remove keyboard focus if this element currently holds it.</summary>
    public bool Blur() => Current().Blur();

    /// <summary>Open this <c>&lt;dialog&gt;</c> element modally.</summary>
    public bool ShowModal() => Current().ShowModal();

    /// <summary>Close this <c>&lt;dialog&gt;</c> or popup element.</summary>
    public bool Close() => Current().Close();

    /// <summary>Show this popover element.</summary>
    public bool ShowPopover() => Current().ShowPopover();

    /// <summary>Hide this popover element.</summary>
    public bool HidePopover() => Current().HidePopover();

    /// <summary>Toggle this popover element open or closed.</summary>
    public bool TogglePopover(bool? force = null) => Current().TogglePopover(force);

    /// <summary>Scroll this element into view inside its scroll ancestors.</summary>
    public bool ScrollIntoView(
        UIScrollAlignment block = UIScrollAlignment.Nearest,
        UIScrollAlignment inline = UIScrollAlignment.Nearest
    ) => Current().ScrollIntoView(block, inline);

    public bool Equals(EditorElement? other) =>
        other is not null && _document.Canvas == other._document.Canvas && _inner.Entity == other._inner.Entity;

    public override bool Equals(object? obj) => obj is EditorElement other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_document.Canvas, _inner.Entity);

    public static bool operator ==(EditorElement? left, EditorElement? right) => Equals(left, right);

    public static bool operator !=(EditorElement? left, EditorElement? right) => !Equals(left, right);
}
