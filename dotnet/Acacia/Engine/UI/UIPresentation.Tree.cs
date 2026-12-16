namespace Acacia.Engine.UI;

public sealed partial class UIPresentation
{
    public bool TryGetTreeExpanded(UIElementId tree, UICollectionKey key, out bool expanded)
    {
        var answer = Call(
            UIAbi.UIPresentationCommand.TryGetTreeExpanded,
            UIAbi.UICommandTreeKey.Size,
            (builder, arguments) =>
            {
                UIMessageBuilder.Element(arguments, UIAbi.UICommandTreeKey.element, tree);
                builder.Key(arguments, UIAbi.UICommandTreeKey.key, key);
            }
        );
        expanded = answer.Boolean;
        return answer.Success;
    }

    public bool TrySetTreeExpanded(UIElementId tree, UICollectionKey key, bool expanded) =>
        Call(UIAbi.UIPresentationCommand.TrySetTreeExpanded, UIAbi.UICommandTreeKeyFlag.Size, (builder, arguments) =>
        {
            UIMessageBuilder.Element(arguments, UIAbi.UICommandTreeKeyFlag.element, tree);
            builder.Key(arguments, UIAbi.UICommandTreeKeyFlag.key, key);
            UIMessageBuilder.U32(arguments, UIAbi.UICommandTreeKeyFlag.expanded, expanded ? 1u : 0u);
        }).Success;
}
