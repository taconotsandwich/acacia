using System.Buffers;
using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// The typed value facets of a mounted element: what it says, what number it
/// holds, whether it is checked, enabled or shown, and what it has selected.
///
/// Every accessor is a <c>Try</c>: an element that offers no such facet — a
/// label holds no number, a button selects nothing — is an answer, not a
/// fault, and comes back as <c>false</c> with the output left at its default.
/// A call that could not be made at all still throws, so a wrong argument
/// never hides inside a quiet <c>false</c>.
/// </summary>
public sealed partial class UiPresentation
{
    private const string ReadTextFailed = "Failed to read UI presentation text";
    private const string ReadCheckedFailed = "Failed to read UI presentation checked state";
    private const string SetCheckedFailed = "Failed to set UI presentation checked state";
    private const string ReadEnabledFailed = "Failed to read UI presentation enabled state";
    private const string SetEnabledFailed = "Failed to set UI presentation enabled state";
    private const string ReadVisibleFailed = "Failed to read UI presentation visibility";
    private const string SetVisibleFailed = "Failed to set UI presentation visibility";

    /// <summary>
    /// Read the text of an element's writable text slot. An element that holds
    /// child elements or several authored runs holds no slot and answers
    /// <c>false</c>; an element whose slot is empty answers <c>true</c> with an
    /// empty string.
    /// </summary>
    public unsafe bool TryGetText(string elementId, out string text)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        text = string.Empty;
        fixed (byte* idPtr = idBytes)
        {
            int length;
            StatusCode probe = NativeMethods.acacia_ui_presentation_get_text(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                IntPtr.Zero,
                0,
                (nint)(&length));
            if (!HandleFacetStatus(probe, ReadTextFailed))
                return false;
            if (length <= 0)
                return true;
            byte[] buffer = ArrayPool<byte>.Shared.Rent(length);
            try
            {
                int written;
                StatusCode status;
                fixed (byte* textPtr = buffer)
                {
                    status = NativeMethods.acacia_ui_presentation_get_text(
                        _canvas.Inner,
                        (nint)idPtr,
                        idBytes.Length,
                        (nint)textPtr,
                        length,
                        (nint)(&written));
                }
                if (!HandleFacetStatus(status, ReadTextFailed))
                    return false;
                if (written > length)
                    throw new InvalidOperationException("Native UI text grew between the two reads.");
                text = Encoding.UTF8.GetString(buffer, 0, written);
                return true;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(buffer);
            }
        }
    }

    /// <summary>Read the numeric value of an element that holds one.</summary>
    public unsafe bool TryGetNumber(string elementId, out double value)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        double read = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = NativeMethods.acacia_ui_presentation_get_number(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)(&read));
        }
        bool answered = HandleFacetStatus(status, "Failed to read UI presentation number");
        value = answered ? read : 0;
        return answered;
    }

    /// <summary>
    /// Set the numeric value of an element that holds one. The value is clamped
    /// into the range the element was authored with, so a write past an end is
    /// that end rather than a refusal.
    /// </summary>
    public unsafe bool TrySetNumber(string elementId, double value)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "UI presentation numbers must be finite.");
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_number(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                value);
            return HandleFacetStatus(status, "Failed to set UI presentation number");
        }
    }

    /// <summary>Read whether a two-state control is checked.</summary>
    public bool TryGetChecked(string elementId, out bool value) => TryGetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_get_checked,
        ReadCheckedFailed,
        out value);

    /// <summary>Check or uncheck a two-state control.</summary>
    public bool TrySetChecked(string elementId, bool value) => TrySetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_set_checked,
        SetCheckedFailed,
        value);

    /// <summary>Read whether an element responds to input.</summary>
    public bool TryGetEnabled(string elementId, out bool value) => TryGetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_get_enabled,
        ReadEnabledFailed,
        out value);

    /// <summary>Enable or disable an element and everything inside it.</summary>
    public bool TrySetEnabled(string elementId, bool value) => TrySetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_set_enabled,
        SetEnabledFailed,
        value);

    /// <summary>
    /// Read whether the runtime visibility gate on an element is open. This is
    /// the gate, not what the element resolves to: an element the author hid
    /// reports the gate it was given, so a write and the read after it agree.
    /// </summary>
    public bool TryGetVisible(string elementId, out bool value) => TryGetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_get_visible,
        ReadVisibleFailed,
        out value);

    /// <summary>
    /// Show or hide an element at runtime. Hiding takes it and everything under
    /// it out of layout, paint, hit-testing and the accessibility tree; showing
    /// removes the runtime gate and nothing else, so an element the author hid
    /// with <c>display: none</c> or <c>visibility: hidden</c> stays hidden.
    /// </summary>
    public bool TrySetVisible(string elementId, bool value) => TrySetFlag(
        elementId,
        NativeMethods.acacia_ui_presentation_set_visible,
        SetVisibleFailed,
        value);

    /// <summary>
    /// Read the position a single-selection element has selected.
    /// <paramref name="index"/> is <c>null</c> when the element has selected
    /// nothing, which is a different answer from an element that never selects.
    /// </summary>
    public unsafe bool TryGetSelectedIndex(string elementId, out long? index)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte present = 0;
        long selected = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = NativeMethods.acacia_ui_presentation_get_selected_index(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)(&present),
                (nint)(&selected));
        }
        index = null;
        if (!HandleFacetStatus(status, "Failed to read UI presentation selected index"))
            return false;
        if (present > 1)
            throw new InvalidOperationException("Native UI selection returned an invalid boolean value.");
        index = present != 0 ? selected : null;
        return true;
    }

    /// <summary>
    /// Select the record at <paramref name="index"/> on a single-selection
    /// element, or select nothing when it is <c>null</c>.
    /// </summary>
    public unsafe bool TrySetSelectedIndex(string elementId, long? index)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        if (index.HasValue && index.Value < 0)
            throw new ArgumentOutOfRangeException(nameof(index), "UI selection positions start at zero.");
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_selected_index(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                index.HasValue ? (byte)1 : (byte)0,
                index ?? 0);
            return HandleFacetStatus(status, "Failed to set UI presentation selected index");
        }
    }

    private delegate StatusCode FlagReader(Entity canvas, nint idPtr, int idLen, nint outValue);

    private delegate StatusCode FlagWriter(Entity canvas, nint idPtr, int idLen, byte value);

    /// <summary>
    /// Read one boolean facet. The facets differ only in which native entry
    /// point answers them, so they share the argument checks, the pinning and
    /// the rule that a byte outside zero and one is a broken runtime.
    /// </summary>
    private unsafe bool TryGetFlag(string elementId, FlagReader read, string operation, out bool value)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte flag = 0;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        {
            status = read(_canvas.Inner, (nint)idPtr, idBytes.Length, (nint)(&flag));
        }
        value = false;
        if (!HandleFacetStatus(status, operation))
            return false;
        value = ReadFlag(flag, operation);
        return true;
    }

    /// <summary>
    /// Read one boolean the runtime answered with. A byte outside zero and one
    /// is a broken runtime rather than an answer.
    /// </summary>
    private static bool ReadFlag(byte value, string operation)
    {
        if (value > 1)
            throw new InvalidOperationException($"{operation}: the runtime returned an invalid boolean value.");
        return value != 0;
    }

    /// <summary>Write one boolean facet.</summary>
    private unsafe bool TrySetFlag(string elementId, FlagWriter write, string operation, bool value)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        {
            StatusCode status = write(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                value ? (byte)1 : (byte)0);
            return HandleFacetStatus(status, operation);
        }
    }

    /// <summary>
    /// Turn one facet command's status into an answer. A missing element and an
    /// element that offers no such facet are both <c>false</c>: the caller asked
    /// a question this document does not answer. Anything else is a call that
    /// should not have been made and throws.
    /// </summary>
    private static bool HandleFacetStatus(StatusCode status, string operation)
    {
        return status switch
        {
            StatusCode.Ok => true,
            StatusCode.ComponentNotFound or StatusCode.InvalidHandle or StatusCode.InvalidArgument => false,
            _ => throw new InvalidOperationException(NativeErrors.Describe(operation, status)),
        };
    }
}
