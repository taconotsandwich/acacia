namespace Acacia.Engine.UI;

public sealed partial class UiPresentation
{
    public bool TryGetTreeExpanded(UiElementId tree, UiCollectionKey key, out bool expanded)
    {
        var answer = Call(UiAbi.UiPresentationCommand.TryGetTreeExpanded, UiAbi.UiCommandTreeKey.Size, (builder, arguments) =>
        {
            UiMessageBuilder.Element(arguments, UiAbi.UiCommandTreeKey.element, tree);
            builder.Key(arguments, UiAbi.UiCommandTreeKey.key, key);
        });
        expanded = answer.Boolean;
        return answer.Success;
    }

    public bool TrySetTreeExpanded(UiElementId tree, UiCollectionKey key, bool expanded) =>
        Call(UiAbi.UiPresentationCommand.TrySetTreeExpanded, UiAbi.UiCommandTreeKeyFlag.Size, (builder, arguments) =>
        {
            UiMessageBuilder.Element(arguments, UiAbi.UiCommandTreeKeyFlag.element, tree);
            builder.Key(arguments, UiAbi.UiCommandTreeKeyFlag.key, key);
            UiMessageBuilder.U32(arguments, UiAbi.UiCommandTreeKeyFlag.expanded, expanded ? 1u : 0u);
        }).Success;
}
