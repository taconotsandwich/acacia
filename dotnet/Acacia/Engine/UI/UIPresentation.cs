using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

public enum UiPresentationStyleProperty : byte
{
    Display = 0,
    Opacity = 1,
    PointerEvents = 2,
    Left = 3,
    Top = 4,
    Width = 5,
    Height = 6,
    MinHeight = 7,
    BackgroundColor = 8,
    Position = 9,
    MarginLeft = 10,
    MarginTop = 11,
    BackgroundImage = 12,
    Color = 13,
    ZIndex = 14,
}

public enum UiPresentationEventType : byte
{
    Mounted = 0,
    Unmounted = 1,
    PointerEnter = 2,
    PointerExit = 3,
    PointerDown = 4,
    PointerUp = 5,
    Click = 6,
    Scroll = 7,
}

public readonly record struct UiActionId(ulong Value)
{
    public static UiActionId None => default;

    public static UiActionId From(string action)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(action);
        byte[] bytes = Encoding.UTF8.GetBytes(action);
        ulong hash = 0xcbf29ce484222325UL;
        foreach (byte value in bytes)
        {
            hash ^= value;
            hash *= 0x100000001b3UL;
        }
        return new UiActionId(hash == 0 ? 1 : hash);
    }

    public bool IsNone => Value == 0;
}

public readonly record struct UiPresentationActionEvent(
    UiActionId Action,
    UiPresentationEventType Type,
    Vector2 Position,
    Vector2 Delta,
    byte Button);

public readonly record struct UiPresentationHit(bool Hit, UiActionId Action);

/// <summary>
/// Runtime presentation state for one authored UI document. This surface can
/// update existing authored IDs and consume semantic actions, but cannot create
/// elements or change document structure.
/// </summary>
public sealed class UiPresentation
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

    public unsafe bool TrySetStyle(
        string elementId,
        UiPresentationStyleProperty property,
        string value)
    {
        EnumGuards.ThrowIfUndefined(property, nameof(property));
        byte[] idBytes = EncodeRequired(elementId, nameof(elementId));
        ArgumentNullException.ThrowIfNull(value);
        byte[] valueBytes = Encoding.UTF8.GetBytes(value);
        EntityGuards.EnsureAlive(_canvas.Inner);
        fixed (byte* idPtr = idBytes)
        fixed (byte* valuePtr = valueBytes)
        {
            StatusCode status = NativeMethods.acacia_ui_presentation_set_style(
                _canvas.Inner,
                (nint)idPtr,
                idBytes.Length,
                (byte)property,
                (nint)valuePtr,
                valueBytes.Length);
            return HandleMutationStatus(status, "Failed to set UI presentation style");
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

    public unsafe int ReadActions(Span<UiPresentationActionEvent> destination)
    {
        if (destination.IsEmpty)
            return 0;
        if (destination.Length > 256)
            throw new ArgumentOutOfRangeException(nameof(destination), "At most 256 UI actions may be read at once.");

        EntityGuards.EnsureAlive(_canvas.Inner);
        Span<FfiUiActionEvent> native = stackalloc FfiUiActionEvent[destination.Length];
        fixed (FfiUiActionEvent* nativePtr = native)
        {
            int count = NativeMethods.acacia_ui_presentation_actions_read(
                _canvas.Inner,
                (nint)nativePtr,
                native.Length);
            if (count < 0 || count > destination.Length)
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read UI presentation actions", StatusCode.InternalError));
            for (int index = 0; index < count; index++)
            {
                UiPresentationEventType type = (UiPresentationEventType)native[index].EventType;
                EnumGuards.ThrowIfUndefined(type, nameof(UiPresentationEventType));
                destination[index] = new UiPresentationActionEvent(
                    new UiActionId(native[index].ActionId),
                    type,
                    new Vector2(native[index].X, native[index].Y),
                    new Vector2(native[index].Dx, native[index].Dy),
                    native[index].Button);
            }
            return count;
        }
    }

    public unsafe UiPresentationHit HitTestWindow(Vector2 logicalWindowPosition)
    {
        if (!float.IsFinite(logicalWindowPosition.X) || !float.IsFinite(logicalWindowPosition.Y))
            throw new ArgumentOutOfRangeException(nameof(logicalWindowPosition), "UI hit-test position must be finite.");
        EntityGuards.EnsureAlive(_canvas.Inner);
        byte hit;
        ulong actionId;
        StatusCode status = NativeMethods.acacia_ui_presentation_hit_test_window(
            _canvas.Inner,
            logicalWindowPosition.X,
            logicalWindowPosition.Y,
            (nint)(&hit),
            (nint)(&actionId));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Failed to hit-test UI presentation", status));
        if (hit > 1)
            throw new InvalidOperationException("Native UI hit-test returned an invalid boolean value.");
        return new UiPresentationHit(hit != 0, new UiActionId(actionId));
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
