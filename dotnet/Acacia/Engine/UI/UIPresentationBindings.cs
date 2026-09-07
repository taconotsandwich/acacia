namespace Acacia.Engine.UI;
public readonly record struct UiBindingWrite(UiBindingId Binding, UiValue Value);
public sealed partial class UiPresentation
{
    public bool TryGetBinding(UiBindingId binding, out UiValue value)
    {
        var document = Document;
        var answer = Call(UiAbi.UiPresentationCommand.TryGetBinding, UiAbi.UiCommandBinding.Size, (_, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandBinding.document_instance, document.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandBinding.binding, binding.Value);
        });
        value = answer.Value;
        return answer.Success;
    }
    public bool TrySetBinding(UiBindingId binding, UiValue value)
    {
        var document = Document;
        return Call(UiAbi.UiPresentationCommand.TrySetBinding, UiAbi.UiCommandBindingValue.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandBindingValue.document_instance, document.Value);
            UiMessageBuilder.U32(a, UiAbi.UiCommandBindingValue.binding, binding.Value);
            b.Value(a, UiAbi.UiCommandBindingValue.value, value);
        }).Success;
    }
    public bool ApplyBindings(IReadOnlyList<UiBindingWrite> updates)
    {
        ArgumentNullException.ThrowIfNull(updates);
        var document = Document;
        return Call(UiAbi.UiPresentationCommand.ApplyBindings, UiAbi.UiCommandBindingUpdates.Size, (b, a) => {
            UiMessageBuilder.U64(a, UiAbi.UiCommandBindingUpdates.document_instance, document.Value);
            byte[] values = new byte[checked(updates.Count * UiAbi.UiBindingUpdate.Size)];
            for (int i = 0; i < updates.Count; i++) {
                int at = i * UiAbi.UiBindingUpdate.Size;
                UiMessageBuilder.U32(values, at + UiAbi.UiBindingUpdate.binding, updates[i].Binding.Value);
                b.Value(values, at + UiAbi.UiBindingUpdate.value, updates[i].Value);
            }
            UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates, b.Push(values, UiAbi.UiBindingUpdate.Align));
            UiMessageBuilder.U32(a, UiAbi.UiCommandBindingUpdates.updates + 4, (uint)updates.Count);
        }).Success;
    }
}
