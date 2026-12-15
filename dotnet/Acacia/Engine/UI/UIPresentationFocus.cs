using System.Numerics;
namespace Acacia.Engine.UI;
public enum UIFocusDirection : uint { Next, Previous, Left, Right, Up, Down }
public readonly record struct UIElementRect(ulong Window, Vector2 Position, Vector2 Size);
public sealed partial class UIPresentation
{
    public bool TryFocus(UIElementId element) => Target(UIAbi.UIPresentationCommand.TryFocus, element).Success;
    public bool ClearFocus(ulong window) => Call(UIAbi.UIPresentationCommand.ClearFocus, UIAbi.UICommandWindow.Size,
        (_, a) => UIMessageBuilder.U64(a, UIAbi.UICommandWindow.window, window)).Success;
    public bool MoveFocus(ulong window, UIFocusDirection direction, out UIElementId? focused)
    {
        EnumGuards.ThrowIfUndefined(direction, nameof(direction));
        var answer = Call(UIAbi.UIPresentationCommand.MoveFocus, UIAbi.UICommandWindowDirection.Size, (_, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandWindowDirection.window, window);
            UIMessageBuilder.U32(a, UIAbi.UICommandWindowDirection.direction, (uint)direction);
        });
        focused = answer.Element;
        return answer.Success;
    }
    public bool TryOpenPopup(UIElementId popup, UIElementId? anchor = null) =>
        Call(UIAbi.UIPresentationCommand.TryOpenPopup, UIAbi.UICommandPopupAnchor.Size, (_, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandPopupAnchor.popup, popup);
            UIMessageBuilder.OptionalElement(a, UIAbi.UICommandPopupAnchor.anchor, anchor);
        }).Success;

    public bool TryOpenModal(UIElementId popup, UIElementId? anchor = null) =>
        Call(UIAbi.UIPresentationCommand.TryOpenModal, UIAbi.UICommandPopupAnchor.Size, (_, a) => {
            UIMessageBuilder.Element(a, UIAbi.UICommandPopupAnchor.popup, popup);
            UIMessageBuilder.OptionalElement(a, UIAbi.UICommandPopupAnchor.anchor, anchor);
        }).Success;
    public bool TryClosePopup(UIElementId popup) => Target(UIAbi.UIPresentationCommand.TryClosePopup, popup).Success;
    public UIPresentationHit HitTestWindow(ulong window, Vector2 position)
    {
        var answer = Call(UIAbi.UIPresentationCommand.HitTestWindow, UIAbi.UICommandHitTest.Size, (_, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandHitTest.window, window);
            UIMessageBuilder.F32(a, UIAbi.UICommandHitTest.window_x, position.X);
            UIMessageBuilder.F32(a, UIAbi.UICommandHitTest.window_y, position.Y);
        });
        if (!answer.Success) throw new InvalidOperationException("UI window is not mounted");
        return answer.Hit;
    }
}
