using Acacia.Engine;
using Acacia.Engine.UI;

namespace Acacia.Editor;

/// <summary>Write-only inline CSS declaration block of an <see cref="EditorElement"/>.</summary>
public readonly struct EditorStyleDeclaration
{
    private readonly EditorElement _element;

    internal EditorStyleDeclaration(EditorElement element) => _element = element;

    /// <summary>
    /// Set inline CSS property <paramref name="property"/> to <paramref name="value"/> (empty removes it).
    /// </summary>
    public unsafe bool SetProperty(string property, string value)
    {
        byte[] propBytes = UIDomInterop.EncodeUtf8(property, nameof(property));
        byte[] valBytes = UIDomInterop.EncodeUtf8(value, nameof(value));
        byte changed = 0;
        fixed (byte* propPtr = propBytes)
        fixed (byte* valPtr = valBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_style_set_property(
                _element.Canvas,
                _element.Inner,
                (IntPtr)propPtr,
                propBytes.Length,
                (IntPtr)valPtr,
                valBytes.Length,
                (IntPtr)(&changed)
            );
            UIDomInterop.ThrowIfFailed(status, _element.Inner, "Failed to set inline CSS property");
        }
        return changed != 0;
    }

    /// <summary>Remove inline CSS property <paramref name="property"/>.</summary>
    public unsafe bool RemoveProperty(string property)
    {
        byte[] propBytes = UIDomInterop.EncodeUtf8(property, nameof(property));
        byte removed = 0;
        fixed (byte* propPtr = propBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_element_style_remove_property(
                _element.Canvas,
                _element.Inner,
                (IntPtr)propPtr,
                propBytes.Length,
                (IntPtr)(&removed)
            );
            UIDomInterop.ThrowIfFailed(status, _element.Inner, "Failed to remove inline CSS property");
        }
        return removed != 0;
    }
}
