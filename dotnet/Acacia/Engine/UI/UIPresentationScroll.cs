namespace Acacia.Engine.UI;
public enum UiScrollAlignment : uint { Start, Center, End, Nearest }
public sealed partial class UiPresentation
{
    public bool TrySetScrollOffset(UiElementId element, float x, float y) =>
        Call(UiAbi.UiPresentationCommand.TrySetScrollOffset, UiAbi.UiCommandScrollOffset.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandScrollOffset.element, element);
            UiMessageBuilder.F32(a, UiAbi.UiCommandScrollOffset.x, x);
            UiMessageBuilder.F32(a, UiAbi.UiCommandScrollOffset.y, y);
        }).Success;

    public bool TryScrollIntoView(UiElementId element, UiScrollAlignment block = UiScrollAlignment.Nearest, UiScrollAlignment inline = UiScrollAlignment.Nearest) =>
        Call(UiAbi.UiPresentationCommand.TryScrollIntoView, UiAbi.UiCommandTargetScroll.Size, (_, a) => {
            EnumGuards.ThrowIfUndefined(block, nameof(block));
            EnumGuards.ThrowIfUndefined(inline, nameof(inline));
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetScroll.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetScroll.block, (uint)block);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetScroll.inline, (uint)inline);
        }).Success;
}
