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
    public void SetScrollOffset(Vector2 offset) => Current().ScrollOffset = offset;

    /// <summary>Replace the text content of this element.</summary>
    public void SetTextContent(string text) => Current().TextContent = text;

    /// <summary>Write attribute <paramref name="name"/> to <paramref name="value"/>.</summary>
    public void SetAttribute(string name, string value) => _ = Current().SetAttribute(name, value);

    /// <summary>Remove attribute <paramref name="name"/>.</summary>
    public void RemoveAttribute(string name) => _ = Current().RemoveAttribute(name);

    /// <summary>Set or clear the HTML <c>hidden</c> attribute.</summary>
    public void SetHidden(bool value) => Current().Hidden = value;

    /// <summary>Set whether this control is enabled.</summary>
    public void SetEnabled(bool value) => Current().Enabled = value;

    /// <summary>Set whether this control is disabled.</summary>
    public void SetDisabled(bool value) => Current().Disabled = value;

    /// <summary>Write string control value.</summary>
    public void SetValue(string value) => Current().Value = value;

    /// <summary>Write or clear HTML <c>valueAsNumber</c> for numeric, range, or date/time inputs.</summary>
    public void SetValueAsNumber(double? value) => Current().ValueAsNumber = value;

    /// <summary>Set checked state on a two-state control (checkbox/radio).</summary>
    public void SetChecked(bool value) => Current().Checked = value;

    /// <summary>Set or clear <c>readonly</c> on this control.</summary>
    public void SetReadOnly(bool value) => Current().ReadOnly = value;

    /// <summary>Write HTML <c>inputmode</c> attribute value.</summary>
    public void SetInputMode(string value) => Current().InputMode = value;

    /// <summary>Set expanded state (<c>&lt;details&gt;</c> or <c>aria-expanded</c>).</summary>
    public void SetExpanded(bool value) => Current().Expanded = value;

    /// <summary>Set or clear selected option/item index.</summary>
    public void SetSelectedIndex(long? index) => Current().SelectedIndex = index;

    /// <summary>Set or clear single selected collection/option key.</summary>
    public void SetSelectedKey(UICollectionKey? key) => Current().SelectedKey = key;

    /// <summary>Replace selected keys on a selectable view or multi-select.</summary>
    public void SetSelectedKeys(IReadOnlyList<UICollectionKey> keys) => Current().SelectedKeys = keys;

    /// <summary>
    /// Set text field selection (<paramref name="anchor"/>, <paramref name="focus"/>) UTF-8 byte offsets.
    /// </summary>
    public void SetTextSelection(uint anchor, uint focus) => _ = Current().SetTextSelection(anchor, focus);

    /// <summary>Replace the current text selection in a text control with <paramref name="text"/>.</summary>
    public void ReplaceSelection(string text) => _ = Current().ReplaceSelection(text);

    /// <summary>Replace styled text ranges on this element.</summary>
    public void SetTextRanges(ReadOnlySpan<UITextRange> ranges) => _ = Current().SetTextRanges(ranges);

    /// <summary>Expand or collapse tree branch <paramref name="key"/> on a tree view.</summary>
    public void SetTreeExpanded(UICollectionKey key, bool expanded) => _ = Current().SetTreeExpanded(key, expanded);

    /// <summary>Set or clear custom CSS state <c>:state(name)</c> on this element.</summary>
    public void SetState(string name, bool enabled) => _ = Current().SetState(name, enabled);

    /// <summary>Replace the draw list of a <c>&lt;canvas&gt;</c> element.</summary>
    public void ReplaceDrawList(ReadOnlySpan<UIDrawItem> items) => _ = Current().ReplaceDrawList(items);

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
    public void Focus() => _ = Current().Focus();

    /// <summary>Remove keyboard focus if this element currently holds it.</summary>
    public void Blur() => _ = Current().Blur();

    /// <summary>Open this <c>&lt;dialog&gt;</c> element modally.</summary>
    public void ShowModal() => _ = Current().ShowModal();

    /// <summary>Close this <c>&lt;dialog&gt;</c> or popup element.</summary>
    public void Close() => _ = Current().Close();

    /// <summary>Show this popover element.</summary>
    public void ShowPopover() => _ = Current().ShowPopover();

    /// <summary>Hide this popover element.</summary>
    public void HidePopover() => _ = Current().HidePopover();

    /// <summary>Toggle this popover element open or closed.</summary>
    public void TogglePopover(bool? force = null) => _ = Current().TogglePopover(force);

    /// <summary>Scroll this element into view inside its scroll ancestors.</summary>
    public void ScrollIntoView(
        UIScrollAlignment block = UIScrollAlignment.Nearest,
        UIScrollAlignment inline = UIScrollAlignment.Nearest
    ) => _ = Current().ScrollIntoView(block, inline);

    public bool Equals(EditorElement? other) =>
        other is not null && _document.Canvas == other._document.Canvas && _inner.Entity == other._inner.Entity;

    public override bool Equals(object? obj) => obj is EditorElement other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_document.Canvas, _inner.Entity);

    public static bool operator ==(EditorElement? left, EditorElement? right) => Equals(left, right);

    public static bool operator !=(EditorElement? left, EditorElement? right) => !Equals(left, right);
}
