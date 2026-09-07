using System.Collections.Immutable;
namespace Acacia.Engine.UI;
public sealed partial class UiPresentation
{
    public bool TryGetText(UiElementId element, out string value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetText, element);
        value = answer.Value is UiValue.Text v ? v.Value : string.Empty;
        return answer.Success;
    }
    public bool TryGetNumber(UiElementId element, out double value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetNumber, element);
        value = answer.Value is UiValue.Number v ? v.Value : 0;
        return answer.Success;
    }
    public bool TryGetSelectedIndex(UiElementId element, out long? value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetSelectedIndex, element);
        value = answer.Value is UiValue.Integer v ? v.Value : null;
        return answer.Success;
    }
    public bool TryGetSelectedKey(UiElementId element, out UiCollectionKey? value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetSelectedKey, element);
        value = answer.Value is UiValue.CollectionKey v ? v.Value : null;
        return answer.Success;
    }
    public bool TryGetSelectedKeys(UiElementId element, out ImmutableArray<UiCollectionKey> value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetSelectedKeys, element);
        value = answer.Value is UiValue.CollectionKeys v ? v.Values : [];
        return answer.Success;
    }
    public bool TryGetChecked(UiElementId element, out bool value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetChecked, element);
        value = answer.Boolean;
        return answer.Success;
    }
    public bool TrySetChecked(UiElementId element, bool value) =>
        Call(UiAbi.UiPresentationCommand.TrySetChecked, UiAbi.UiCommandTargetFlag.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetFlag.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetFlag.enabled, value ? 1u : 0u);
        }).Success;
    public bool TryGetEnabled(UiElementId element, out bool value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetEnabled, element);
        value = answer.Boolean;
        return answer.Success;
    }
    public bool TrySetEnabled(UiElementId element, bool value) =>
        Call(UiAbi.UiPresentationCommand.TrySetEnabled, UiAbi.UiCommandTargetFlag.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetFlag.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetFlag.enabled, value ? 1u : 0u);
        }).Success;
    public bool TryGetVisible(UiElementId element, out bool value)
    {
        var answer = Target(UiAbi.UiPresentationCommand.TryGetVisible, element);
        value = answer.Boolean;
        return answer.Success;
    }
    public bool TrySetVisible(UiElementId element, bool value) =>
        Call(UiAbi.UiPresentationCommand.TrySetVisible, UiAbi.UiCommandTargetFlag.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetFlag.element, element);
            UiMessageBuilder.U32(a, UiAbi.UiCommandTargetFlag.enabled, value ? 1u : 0u);
        }).Success;
    public bool TrySetText(UiElementId element, string text) =>
        Call(UiAbi.UiPresentationCommand.TrySetText, UiAbi.UiCommandTargetText.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetText.element, element);
            b.Text(a, UiAbi.UiCommandTargetText.text, text);
        }).Success;
    public bool TrySetNumber(UiElementId element, double number)
    {
        if (!double.IsFinite(number)) throw new ArgumentOutOfRangeException(nameof(number));
        return Call(UiAbi.UiPresentationCommand.TrySetNumber, UiAbi.UiCommandTargetNumber.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetNumber.element, element);
            UiMessageBuilder.U64(a, UiAbi.UiCommandTargetNumber.number, BitConverter.DoubleToUInt64Bits(number));
        }).Success;
    }
    public bool TrySetSelectedIndex(UiElementId element, long? index) =>
        Call(UiAbi.UiPresentationCommand.TrySetSelectedIndex, UiAbi.UiCommandTargetIndex.Size, (_, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetIndex.element, element);
            if (index.HasValue) {
                UiMessageBuilder.U32(a, UiAbi.UiCommandTargetIndex.index, 1);
                UiMessageBuilder.U64(a, UiAbi.UiCommandTargetIndex.index + UiAbi.UiOptionI64.value, unchecked((ulong)index.Value));
            }
        }).Success;
    public bool TrySetSelectedKey(UiElementId element, UiCollectionKey? key) =>
        Call(UiAbi.UiPresentationCommand.TrySetSelectedKey, UiAbi.UiCommandTargetKey.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetKey.element, element);
            b.OptionalKey(a, UiAbi.UiCommandTargetKey.key, key);
        }).Success;
    public bool TrySetSelectedKeys(UiElementId element, IReadOnlyList<UiCollectionKey> keys) =>
        Call(UiAbi.UiPresentationCommand.TrySetSelectedKeys, UiAbi.UiCommandTargetKeys.Size, (b, a) => {
            UiMessageBuilder.Element(a, UiAbi.UiCommandTargetKeys.element, element);
            b.Keys(a, UiAbi.UiCommandTargetKeys.keys, keys);
        }).Success;
}
