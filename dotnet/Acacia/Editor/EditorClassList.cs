using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>Write-only CSS class token list of an <see cref="EditorElement"/>.</summary>
public readonly struct EditorClassList
{
    private readonly EditorElement _element;

    internal EditorClassList(EditorElement element) => _element = element;

    /// <summary>Add CSS class <paramref name="token"/> if absent.</summary>
    public bool Add(string token) => Set(token, enabled: true);

    /// <summary>Remove CSS class <paramref name="token"/> if present.</summary>
    public bool Remove(string token) => Set(token, enabled: false);

    /// <summary>Add or remove CSS class <paramref name="token"/>.</summary>
    public unsafe bool Set(string token, bool enabled)
    {
        byte[] bytes = UIDomInterop.EncodeUtf8(token, nameof(token));
        byte changed = 0;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_class_set(
                _element.Canvas,
                _element.Inner,
                (IntPtr)ptr,
                bytes.Length,
                (byte)(enabled ? 1 : 0),
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _element.Inner, "Failed to update CSS class");
        }
        return changed != 0;
    }

    /// <summary>Replace <paramref name="oldToken"/> with <paramref name="newToken"/> when present.</summary>
    public unsafe bool Replace(string oldToken, string newToken)
    {
        byte[] oldBytes = UIDomInterop.EncodeUtf8(oldToken, nameof(oldToken));
        byte[] newBytes = UIDomInterop.EncodeUtf8(newToken, nameof(newToken));
        byte replaced = 0;
        fixed (byte* oldPtr = oldBytes)
        fixed (byte* newPtr = newBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_class_replace(
                _element.Canvas,
                _element.Inner,
                (IntPtr)oldPtr,
                oldBytes.Length,
                (IntPtr)newPtr,
                newBytes.Length,
                (IntPtr)(&replaced)
            );
            UIDomInterop.ThrowIfFailed(status, _element.Inner, "Failed to replace CSS class");
        }
        return replaced != 0;
    }
}
