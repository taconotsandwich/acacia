namespace Acacia.Engine.UI;
public enum UIScrollAlignment : uint { Start, Center, End, Nearest }
public sealed partial class UIPresentation
{
    public bool TryScrollIntoView(UIElementId element, UIScrollAlignment block = UIScrollAlignment.Nearest, UIScrollAlignment inline = UIScrollAlignment.Nearest) =>
        Call(UIAbi.UIPresentationCommand.TryScrollIntoView, UIAbi.UICommandTargetScroll.Size, (_, a) => {
            EnumGuards.ThrowIfUndefined(block, nameof(block));
            EnumGuards.ThrowIfUndefined(inline, nameof(inline));
            UIMessageBuilder.Element(a, UIAbi.UICommandTargetScroll.element, element);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetScroll.block, (uint)block);
            UIMessageBuilder.U32(a, UIAbi.UICommandTargetScroll.inline, (uint)inline);
        }).Success;
}
