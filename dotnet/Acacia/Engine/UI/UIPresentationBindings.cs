namespace Acacia.Engine.UI;
public readonly record struct UIBindingWrite(UIBindingId Binding, UIValue Value);
public sealed partial class UIPresentation
{
    public bool TryGetBinding(UIBindingId binding, out UIValue value)
    {
        var document = Document;
        var answer = Call(UIAbi.UIPresentationCommand.TryGetBinding, UIAbi.UICommandBinding.Size, (_, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandBinding.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandBinding.binding, binding.Value);
        });
        value = answer.Value;
        return answer.Success;
    }
    public bool TrySetBinding(UIBindingId binding, UIValue value)
    {
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.TrySetBinding, UIAbi.UICommandBindingValue.Size, (b, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandBindingValue.document_instance, document.Value);
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingValue.binding, binding.Value);
            b.Value(a, UIAbi.UICommandBindingValue.value, value);
        }).Success;
    }
    public bool ApplyBindings(IReadOnlyList<UIBindingWrite> updates)
    {
        ArgumentNullException.ThrowIfNull(updates);
        var document = Document;
        return Call(UIAbi.UIPresentationCommand.ApplyBindings, UIAbi.UICommandBindingUpdates.Size, (b, a) => {
            UIMessageBuilder.U64(a, UIAbi.UICommandBindingUpdates.document_instance, document.Value);
            byte[] values = new byte[checked(updates.Count * UIAbi.UIBindingUpdate.Size)];
            for (int i = 0; i < updates.Count; i++) {
                int at = i * UIAbi.UIBindingUpdate.Size;
                UIMessageBuilder.U32(values, at + UIAbi.UIBindingUpdate.binding, updates[i].Binding.Value);
                b.Value(values, at + UIAbi.UIBindingUpdate.value, updates[i].Value);
            }
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates, b.Push(values, UIAbi.UIBindingUpdate.Align));
            UIMessageBuilder.U32(a, UIAbi.UICommandBindingUpdates.updates + 4, (uint)updates.Count);
        }).Success;
    }
}
