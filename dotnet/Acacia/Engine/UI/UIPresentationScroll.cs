namespace Acacia.Engine.UI;
public enum UiScrollAlignment : uint { Start, Center, End, Nearest }
public sealed partial class UiPresentation
{
    public bool TryScrollIntoView(UiElementId element, UiScrollAlignment block = UiScrollAlignment.Nearest, UiScrollAlignment inline = UiScrollAlignment.Nearest) =>
        Call(UiAbi.UiPresentationCommand.TryScrollIntoView, UiAbi.UiCommandTargetScroll.Size, (_, a) => {
            EnumGuards.ThrowIfUndefined(block, nameof(block));
            EnumGuards.ThrowIfUndefined(inline, nameof(inline));
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetScroll.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetScroll.block, (uint)block);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetScroll.inline, (uint)inline);
        }).Success;
}
