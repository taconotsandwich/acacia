namespace Acacia.Engine;

public readonly partial struct InputAction<T>
{
    public unsafe int BindingCount(ControlScheme scheme)
    {
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        fixed (byte* ptr = name)
        {
            int count = NativeMethods.acacia_input_binding_count(_user.Index, RequireId(), (IntPtr)ptr, name.Length);
            if (count < 0)
                throw new InvalidOperationException("Input action or user is no longer valid.");
            return count;
        }
    }

    public InputBindingSlot Binding(ControlScheme scheme, int index = 0) =>
        Binding(scheme, InputCompositePart.None, index);

    public unsafe InputBindingSlot Binding(ControlScheme scheme, InputCompositePart part, int index = 0)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        EnumGuards.ThrowIfUndefined(part, nameof(part));
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        InputBindingKey key = default;
        fixed (byte* ptr = name)
        {
            InputBindingNative.Require(
                NativeMethods.acacia_input_binding_resolve(
                    _user.Index,
                    RequireId(),
                    (IntPtr)ptr,
                    name.Length,
                    (uint)index,
                    (byte)part,
                    (IntPtr)(&key)
                )
            );
        }
        return new(key);
    }
}
