using System.Numerics;
using System.Text;

namespace Acacia.Engine.UI;

/// <summary>
/// Stable identifier of one canonical style longhand. The numbers are the
/// engine's own property ids and never change; shorthands are expanded before
/// the cascade, so they have no identifier and cannot be set at runtime.
/// </summary>
public enum UiPropertyId : uint
{
    Display = 1,
    Position = 2,
    Overflow = 3,
    Visibility = 4,
    PointerEvents = 5,
    Cursor = 6,
    ZIndex = 7,

    FlexDirection = 20,
    FlexWrap = 21,
    JustifyContent = 22,
    AlignItems = 23,
    AlignSelf = 24,
    FlexGrow = 25,
    FlexShrink = 26,
    FlexBasis = 27,
    Gap = 28,

    GridTemplateColumns = 40,
    GridTemplateRows = 41,
    GridColumn = 42,
    GridRow = 43,

    Width = 60,
    Height = 61,
    MinWidth = 62,
    MinHeight = 63,
    MaxWidth = 64,
    MaxHeight = 65,

    Top = 80,
    Right = 81,
    Bottom = 82,
    Left = 83,

    MarginTop = 90,
    MarginRight = 91,
    MarginBottom = 92,
    MarginLeft = 93,

    PaddingTop = 100,
    PaddingRight = 101,
    PaddingBottom = 102,
    PaddingLeft = 103,

    BorderTopWidth = 110,
    BorderRightWidth = 111,
    BorderBottomWidth = 112,
    BorderLeftWidth = 113,

    BorderTopColor = 120,
    BorderRightColor = 121,
    BorderBottomColor = 122,
    BorderLeftColor = 123,

    BorderTopLeftRadius = 130,
    BorderTopRightRadius = 131,
    BorderBottomRightRadius = 132,
    BorderBottomLeftRadius = 133,

    BorderImageSource = 140,
    BorderImageSlice = 141,
    BorderImageWidth = 142,
    BorderImageRepeat = 143,

    BackgroundColor = 150,
    BackgroundImage = 151,
    BackgroundSize = 152,
    BackgroundPosition = 153,
    BackgroundRepeat = 154,

    Color = 170,
    FontFamily = 171,
    FontSize = 172,
    FontWeight = 173,
    LineHeight = 174,
    TextAlign = 175,

    Opacity = 190,
    BoxShadow = 191,
    Transition = 192,
}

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

public readonly record struct UiPresentationActionEvent(
    UiActionId Action,
    UiActionKind Kind,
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
        UiPropertyId property,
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
                (uint)property,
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
                UiActionKind kind = (UiActionKind)native[index].Kind;
                EnumGuards.ThrowIfUndefined(kind, nameof(UiActionKind));
                destination[index] = new UiPresentationActionEvent(
                    new UiActionId(native[index].ActionId),
                    kind,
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
        uint actionId;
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
