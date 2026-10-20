using System.Numerics;
namespace Acacia.Engine.UI;
public enum UiFocusDirection : uint { Next, Previous, Left, Right, Up, Down }
public readonly record struct UiElementRect(ulong Window, Vector2 Position, Vector2 Size);
public sealed partial class UiPresentation
{
    public bool TryFocus(UiElementId element) => Target(UiAbi.UiPresentationCommand.TryFocus, element).Success;
    public bool TryGetFocusWithin(UiElementId element, out bool value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetFocusWithin, element);
        value = answer.Boolean;
        return answer.Success;
    }
    public bool ClearFocus(ulong window) => Call(UiAbi.UiPresentationCommand.ClearFocus, UiAbi.UiCommandWindow.Size,
        (_, a) => UiMessageBuilder.U64(a, UiAbi.UiCommandWindow.window, window)).Success;
    public bool MoveFocus(ulong window, UiFocusDirection direction, out UiElementId? focused)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        var answer = Call(UiAbi.UiPresentationCommand.MoveFocus, UiAbi.UiCommandWindowDirection.Size, (_, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandWindowDirection.window, window);
            UiMessageBuilder.U32(a, UiAbi.UiCommandWindowDirection.direction, (uint)direction);
        });
        focused = answer.Element;
        return answer.Success;
    }
    public bool TryGetElementRect(UiElementId element, out UiElementRect rect)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetElementRect, element);
        rect = answer.Rect;
        return answer.Success;
    }
    public bool TryOpenPopup(UiElementId popup, UiElementId? anchor = null) =>
        Call(UiAbi.UiPresentationCommand.TryOpenPopup, UiAbi.UiCommandPopupAnchor.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandPopupAnchor.popup, popup);
            UiMessageBuilder.OptionalElement(a, UiAbi.UiCommandPopupAnchor.anchor, anchor);
        }).Success;
    public bool TryClosePopup(UiElementId popup) => Target(UiAbi.UiPresentationCommand.TryClosePopup, popup).Success;
    public UiPresentationHit HitTestWindow(ulong window, Vector2 position)
    {
        var answer = Call(UiAbi.UiPresentationCommand.HitTestWindow, UiAbi.UiCommandHitTest.Size, (_, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandHitTest.window, window);
            UiMessageBuilder.F32(a, UiAbi.UiCommandHitTest.window_x, position.X);
            UiMessageBuilder.F32(a, UiAbi.UiCommandHitTest.window_y, position.Y);
        });
        if (!answer.Success) throw new InvalidOperationException("UI window is not mounted");
        return answer.Hit;
    }
}
