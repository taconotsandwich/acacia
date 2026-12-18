namespace Acacia.Engine.Input;

public readonly struct InputUserBindings
{
    private readonly InputUser _user;

    internal InputUserBindings(InputUser user) => _user = user;

    public void ResetAll() => InputBindingNative.Require(NativeMethods.acacia_input_bindings_reset(_user.Index));

    public unsafe bool TryFindConflict(InputBindingSlot slot, InputControlPath path, out InputBindingSlot conflict)
    {
        if (!_user.IsValid || slot.User != _user)
            throw new ArgumentException("The slot must belong to this user.", nameof(slot));
        slot.RequireValid();
        if (path.IsNone)
            throw new ArgumentException("A conflict query needs a control path.", nameof(path));
        InputBindingKey key = slot.Key;
        InputBindingKey found = default;
        InputBindingNative.Require(
            NativeMethods.acacia_input_binding_conflict((IntPtr)(&key), path.Id, (IntPtr)(&found))
        );
        conflict = new(found);
        return found.ActionId != 0;
    }

    public InputBindingOverrides Save() => InputBindingOverrides.Save(_user);

    public unsafe void Load(InputBindingOverrides overrides)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        byte[] text = RuntimeReferenceGuards.StrictUtf8.GetBytes(overrides.ToToml());
        fixed (byte* ptr = text)
            InputBindingNative.Require(
                NativeMethods.acacia_input_binding_overrides_load(_user.Index, (IntPtr)ptr, text.Length)
            );
    }
}
