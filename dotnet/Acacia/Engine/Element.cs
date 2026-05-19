using System;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// A handle to a UI element within a canvas document. Provides methods to
/// read/write text content, attributes, CSS classes, and inline styles.
/// </summary>
public sealed class Element
{
    internal readonly ulong Handle;
    private ElementStyle? _style;

    internal Element(ulong handle) { Handle = handle; }

    /// <summary>Access the inline style properties of this element.</summary>
    public ElementStyle Style => _style ??= new ElementStyle(Handle);

    public bool IsHovered => HasPseudoState(0x01);
    public bool IsActive => HasPseudoState(0x02);
    public bool IsFocused => HasPseudoState(0x04);

    /// <summary>Get or set the text content of this element.</summary>
    public string TextContent
    {
        get
        {
            unsafe
            {
                nint outPtr;
                int outLen;
                var status = NativeMethods.acacia_ui_element_get_text(
                    Handle, (nint)(&outPtr), (nint)(&outLen));
                ThrowIfFailed(status, "Failed to read UI element text");
                if (outLen == 0)
                    return string.Empty;
                string result = Encoding.UTF8.GetString((byte*)outPtr, outLen);
                NativeMethods.acacia_ui_free_string(outPtr, outLen);
                return result;
            }
        }
        set
        {
            byte[] bytes = Encoding.UTF8.GetBytes(value);
            unsafe
            {
                fixed (byte* ptr = bytes)
                {
                    ThrowIfFailed(
                        NativeMethods.acacia_ui_element_set_text(Handle, (nint)ptr, bytes.Length),
                        "Failed to set UI element text");
                }
            }
        }
    }

    /// <summary>Set an attribute on this element.</summary>
    public void SetAttribute(string name, string value)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(name);
        byte[] valueBytes = Encoding.UTF8.GetBytes(value);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* valuePtr = valueBytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_set_attribute(
                        Handle, (nint)namePtr, nameBytes.Length,
                        (nint)valuePtr, valueBytes.Length),
                    "Failed to set UI element attribute");
            }
        }
    }

    /// <summary>
    /// Get an attribute value by name. Returns null if the attribute does not exist.
    /// </summary>
    public string? GetAttribute(string name)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(name);
        unsafe
        {
            nint outPtr;
            int outLen;
            fixed (byte* namePtr = nameBytes)
            {
                var status = NativeMethods.acacia_ui_element_get_attribute(
                    Handle, (nint)namePtr, nameBytes.Length,
                    (nint)(&outPtr), (nint)(&outLen));
                if (status == StatusCode.ComponentNotFound) return null;
                ThrowIfFailed(status, "Failed to read UI element attribute");
            }
            if (outLen == 0) return string.Empty;
            string result = Encoding.UTF8.GetString((byte*)outPtr, outLen);
            NativeMethods.acacia_ui_free_string(outPtr, outLen);
            return result;
        }
    }

    /// <summary>Add a CSS class to this element.</summary>
    public void AddClass(string className)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_add_class(Handle, (nint)ptr, bytes.Length),
                    "Failed to add UI element class");
            }
        }
    }

    /// <summary>Remove a CSS class from this element.</summary>
    public void RemoveClass(string className)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_remove_class(Handle, (nint)ptr, bytes.Length),
                    "Failed to remove UI element class");
            }
        }
    }

    /// <summary>Check whether this element has a given CSS class.</summary>
    public bool HasClass(string className)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(className);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_ui_element_has_class(
                        Handle, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Failed to read UI element class");
            }
            return result != 0;
        }
    }

    private bool HasPseudoState(byte flag)
    {
        unsafe
        {
            byte state;
            ThrowIfFailed(
                NativeMethods.acacia_ui_element_get_pseudo_state(Handle, (nint)(&state)),
                "Failed to read UI element state");
            return (state & flag) != 0;
        }
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
