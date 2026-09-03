using System.Buffers;
using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

public readonly record struct UiActionId(uint Value)
{
    public static UiActionId None => default;

    public static UiActionId From(string action)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(action);
        byte[] bytes = Encoding.UTF8.GetBytes(action);
        uint hash = 0x811c9dc5u;
        foreach (byte value in bytes)
        {
            hash ^= value;
            hash *= 0x01000193u;
        }
        return new UiActionId(hash == 0 ? 1 : hash);
    }

    public bool IsNone => Value == 0;
}

/// <summary>
/// What a logical window point is over: whether anything was hit, the semantic
/// action id of what was, and the point measured from that element's own box.
/// A point over nothing carries no action and the origin, since there is no box
/// to measure from.
/// </summary>
public readonly record struct UiPresentationHit(bool Hit, UiActionId Action, Vector2 Local);

/// <summary>
/// Runtime presentation state for one authored UI document. This surface can
/// update existing authored IDs and consume semantic actions, but cannot create
/// elements or change document structure.
/// </summary>
public sealed partial class UiPresentation
{
    private readonly EntityRef _canvas;

    internal UiPresentation(EntityRef canvas)
    {
        _canvas = canvas;
    }

    public bool IsMounted
    {
        get
        {
            EntityGuards.EnsureAlive(_canvas.Inner);
            return NativeMethods.acacia_ui_presentation_is_mounted(_canvas.Inner) != 0;
        }
    }

    public unsafe bool TrySetText(string elementId, string value)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        ArgumentNullException.ThrowIfNull(value);
        byte[] valueBytes = Encoding.UTF8.GetBytes(value);
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        fixed (byte* valuePtr = valueBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_text(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)valuePtr,
                valueBytes.Length);
            return HandleMutationStatus(status, "Failed to set UI presentation text");
        }
    }

    /// <summary>
    /// Write one canonical longhand on an element, as if the author had
    /// written it inline. The property is named by its engine identifier and
    /// the value is canonical typed data, so nothing composes CSS here and the
    /// engine parses none: the longhand's own registry row decides which
    /// payload kinds and which keywords it takes, and anything else is refused.
    /// </summary>
    public unsafe bool TrySetStyle(string elementId, UiPropertyId property, UiStyleValue value)
    {
        EnumGuards.ThrowIfUndefined(property, nameof(property));
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        Span<byte> encoded = stackalloc byte[UiStyleValue.ByteLength];
        value.WriteTo(encoded);
        fixed (byte* idPtr = idBytes)
        fixed (byte* valuePtr = encoded)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_style(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (uint)property,
                (nint)valuePtr,
                encoded.Length,
                IntPtr.Zero,
                0);
            return HandleMutationStatus(status, "Failed to set UI presentation style");
        }
    }

    /// <summary>
    /// Write a literal string onto one canonical longhand, such as generated
    /// content. The text travels beside the value as the bytes the value
    /// refers to; the engine copies what it keeps.
    /// </summary>
    public unsafe bool TrySetStyle(string elementId, UiPropertyId property, string text)
    {
        EnumGuards.ThrowIfUndefined(property, nameof(property));
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        ArgumentNullException.ThrowIfNull(text);
        byte[] arena = Encoding.UTF8.GetBytes(text);
        EntityGuards.EnsureAlive(_canvas.Inner);
        Span<byte> encoded = stackalloc byte[UiStyleValue.ByteLength];
        UiStyleValue.Text(0, arena.Length).WriteTo(encoded);
        fixed (byte* idPtr = idBytes)
        fixed (byte* valuePtr = encoded)
        fixed (byte* arenaPtr = arena)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_style(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (uint)property,
                (nint)valuePtr,
                encoded.Length,
                (nint)arenaPtr,
                arena.Length);
            return HandleMutationStatus(status, "Failed to set UI presentation style");
        }
    }

    /// <summary>
    /// Clear one canonical longhand's runtime override, handing that longhand
    /// back to the cascade. What the author wrote is untouched and wins again.
    /// </summary>
    public unsafe bool TryClearStyle(string elementId, UiPropertyId property)
    {
        EnumGuards.ThrowIfUndefined(property, nameof(property));
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_clear_style(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (uint)property);
            return HandleMutationStatus(status, "Failed to clear UI presentation style");
        }
    }

    public unsafe bool TrySetClass(string elementId, string className, bool enabled)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        byte[] classBytes = EncodeRequired(className, nameof(className));
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        fixed (byte* classPtr = classBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_class(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)classPtr,
                classBytes.Length,
                enabled ? (byte)1 : (byte)0);
            return HandleMutationStatus(status, "Failed to set UI presentation class");
        }
    }

    /// <summary>
    /// Set or clear one custom presentation state on an element. The name is
    /// the one <c>:state(name)</c> selects on, and nothing about it is stored
    /// on the element: what it holds is the identifier the name interns to.
    /// </summary>
    public unsafe bool TrySetState(string elementId, string stateName, bool enabled)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        byte[] stateBytes = EncodeRequired(stateName, nameof(stateName));
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        fixed (byte* statePtr = stateBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_state(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)statePtr,
                stateBytes.Length,
                enabled ? (byte)1 : (byte)0);
            return HandleMutationStatus(status, "Failed to set UI presentation state");
        }
    }

    /// <summary>
    /// Whether one custom presentation state is set on an element. A name
    /// nothing has interned yet is a state no element can have, so it answers
    /// <see langword="false"/>: reading is not how a state comes into being.
    /// </summary>
    public unsafe bool TryGetState(string elementId, string stateName, out bool enabled)
    {
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        byte[] stateBytes = EncodeRequired(stateName, nameof(stateName));
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte answer;
        StatusCode status;
        fixed (byte* idPtr = idBytes)
        fixed (byte* statePtr = stateBytes)
        {
            status = NativeMethods.acacia_ui_presentation_get_state(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (nint)statePtr,
                stateBytes.Length,
                (nint)(&answer));
        }
        if (!HandleMutationStatus(status, "Failed to read UI presentation state"))
        {
            enabled = false;
            return false;
        }
        enabled = ReadFlag(answer, "Failed to read UI presentation state");
        return true;
    }

    /// <summary>
    /// Read this canvas's retained semantic actions, starting at
    /// <paramref name="cursor"/>. Reading drains nothing: every consumer keeps
    /// its own cursor and independently observes the same actions. Pass the
    /// returned <see cref="UiActionBatch.NextCursor"/> back on the next call.
    /// A cursor older than the retained window comes back as
    /// <see cref="UiActionReadError.CursorOverrun"/>, naming the oldest cursor
    /// still available, rather than as silence.
    /// </summary>
    public unsafe UiActionBatch ReadActions(UiActionCursor cursor)
    {
        EntityGuards.EnsureAlive(_canvas.Inner);
        int length = RequiredActionBytes(cursor);
        byte[] buffer = ArrayPool<byte>.Shared.Rent(length);
        try
        {
            int written;
            fixed (byte* message = buffer)
            {
                written = NativeMethods.acacia_ui_presentation_actions_read(
                    _canvas.Inner,
                    cursor.Value,
                    (nint)message,
                    length);
            }
            if (written < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read UI presentation actions"));
            return UiActionBatch.Decode(buffer.AsSpan(0, written));
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(buffer);
        }
    }

    /// <summary>
    /// How many bytes the next read needs. The native side answers a buffer it
    /// cannot fill with the negated length it wants, and every action batch
    /// carries at least a header and a batch record, so a zero-capacity probe
    /// is always answered that way.
    /// </summary>
    private int RequiredActionBytes(UiActionCursor cursor)
    {
        int probe = NativeMethods.acacia_ui_presentation_actions_read(
            _canvas.Inner,
            cursor.Value,
            IntPtr.Zero,
            0);
        if (probe >= -1)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to read UI presentation actions"));
        return -probe;
    }

    public unsafe UiPresentationHit HitTestWindow(Vector2 logicalWindowPosition)
    {
        if (!float.IsFinite(logicalWindowPosition.X) || !float.IsFinite(logicalWindowPosition.Y))
            throw new ArgumentOutOfRangeException(nameof(logicalWindowPosition), "UI hit-test position must be finite.");
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte hit;
        uint actionId;
        float localX;
        float localY;
        StatusCode status = NativeMethods.acacia_ui_presentation_hit_test_window(
            _canvas.Inner,
            logicalWindowPosition.X,
            logicalWindowPosition.Y,
            (nint)(&hit),
            (nint)(&actionId),
            (nint)(&localX),
            (nint)(&localY));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to hit-test UI presentation", status));
        return new UiPresentationHit(
            ReadFlag(hit, "Failed to hit-test UI presentation"),
            new UiActionId(actionId),
            new Vector2(localX, localY));
    }

    private static byte[] EncodeRequired(string value, string parameterName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(value, parameterName);
        return Encoding.UTF8.GetBytes(value);
    }

    private static bool HandleMutationStatus(StatusCode status, string operation)
    {
        return status switch
        {
            StatusCode.Ok => true,
            StatusCode.ComponentNotFound or StatusCode.InvalidHandle => false,
            _ => throw new InvalidOperationException(NativeErrors.Describe(operation, status)),
        };
    }
}
