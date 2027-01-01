namespace Acacia.Engine.UI;

/// <summary>Live inline CSS declaration block of a DOM <see cref="Element"/>.</summary>
public readonly struct CssStyleDeclaration
{
    private readonly Element _element;

    internal CssStyleDeclaration(Element element) => _element = element;

    /// <summary>Read inline CSS property <paramref name="property"/>, or empty string when absent.</summary>
    public unsafe string GetPropertyValue(string property)
    {
        byte[] propBytes = UIDomInterop.EncodeUtf8(property, nameof(property));
        fixed (byte* propPtr = propBytes)
        {
            IntPtr prop = (IntPtr)propPtr;
            int propLen = propBytes.Length;
            Entity canvas = _element.Canvas;
            Entity inner = _element.Inner;
            return UIDomInterop.ReadString(inner, "Failed to read inline CSS property", (outPtr, outCap, outLen) =>
                NativeMethods.acacia_ui_element_style_get_property(canvas, inner, prop, propLen, outPtr, outCap, outLen)
            );
        }
    }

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

    /// <summary>Remove inline CSS property <paramref name="property"/> and return its previous value.</summary>
    public string RemoveProperty(string property)
    {
        string previous = ReadProperty(property) ?? string.Empty;
        _ = WriteRemoval(property);
        return previous;
    }

    private unsafe string? ReadProperty(string property)
    {
        byte[] propBytes = UIDomInterop.EncodeUtf8(property, nameof(property));
        fixed (byte* propPtr = propBytes)
        {
            IntPtr prop = (IntPtr)propPtr;
            int propLen = propBytes.Length;
            Entity canvas = _element.Canvas;
            Entity inner = _element.Inner;
            return UIDomInterop.TryReadStringAllowUnsupported(
                inner,
                "Failed to read inline CSS property",
                (outPtr, outCap, outLen) =>
                    NativeMethods.acacia_ui_element_style_get_property(
                        canvas,
                        inner,
                        prop,
                        propLen,
                        outPtr,
                        outCap,
                        outLen
                    )
            );
        }
    }

    internal unsafe bool WriteRemoval(string property)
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
