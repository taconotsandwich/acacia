namespace Acacia.Engine.UI;

public sealed partial class UIPresentation
{
    /// <summary>
    /// Replace everything the <c>canvas</c> element <paramref name="element"/> draws with
    /// <paramref name="items"/>. Shapes paint in order and text paints over them; the element keeps
    /// the list until the next replacement, and an empty list draws nothing.
    /// </summary>
    internal bool ReplaceDrawList(UIElementId element, IReadOnlyList<UIDrawItem> items)
    {
        ArgumentNullException.ThrowIfNull(items);
        return Call(UIAbi.UIPresentationCommand.ReplaceDrawList, UIAbi.UICommandDrawList.Size, (b, a) =>
        {
            UIMessageBuilder.Element(a, UIAbi.UICommandDrawList.element, element);
            byte[] records = new byte[checked(items.Count * UIAbi.UIDrawRecord.Size)];
            for (int i = 0; i < items.Count; i++)
                items[i].Write(b, records, i * UIAbi.UIDrawRecord.Size);
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records, b.Push(records, UIAbi.UIDrawRecord.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandDrawList.records + 4, (uint)items.Count);
        }).Success;
    }
}
