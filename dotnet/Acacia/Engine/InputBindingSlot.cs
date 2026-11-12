namespace Acacia.Engine;

public enum InputCompositePart : byte { None, Up, Down, Left, Right, Negative, Positive, Modifier, Modifier2 }

public readonly struct InputBindingSlot : IEquatable<InputBindingSlot>
{
    internal InputBindingSlot(InputBindingKey key) => Key = key;
    internal InputBindingKey Key { get; }
    public bool IsValid => Key.ActionId != 0 && TryState(out _);
    public InputUser User => Key.ActionId == 0 ? default : new(Key.UserIndex);
    public InputAction Action => new(Key.ActionId, InputNames.Read(State.ActionName),
        (InputValueKind)NativeMethods.acacia_input_action_value_kind(Key.UserIndex, Key.ActionId));
    public ControlScheme Scheme => ControlScheme.FromName(InputNames.Read(Key.SchemeId));
    public int Index => checked((int)State.Index);
    public InputCompositePart Part => (InputCompositePart)Key.Part;
    public InputControlPath Path => new(State.Path);
    public InputControlPath DefaultPath => new(State.DefaultPath);
    public InputUsage Usage => new(State.Usage);
    public bool IsOverridden => State.Overridden != 0;
    public string DisplayName => InputNames.Read(State.DisplayName);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
    public unsafe AssetRef<TextureAsset>? Glyph
    {
        get
        {
            RequireValid();
            InputBindingKey key = Key;
            FfiAssetRef glyph = default;
            return NativeMethods.acacia_input_binding_glyph((IntPtr)(&key), (IntPtr)(&glyph)) == 0
                ? null : AssetRef<TextureAsset>.From(glyph.ToGuid());
        }
    }
#endif

    public unsafe void Override(InputControlPath path)
    {
        RequireValid();
        if (path.IsNone) throw new ArgumentException("A binding override needs a control path.", nameof(path));
        InputBindingKey key = Key;
        InputBindingNative.Require(NativeMethods.acacia_input_binding_override((IntPtr)(&key), path.Id));
    }

    public unsafe void Reset()
    {
        RequireValid();
        InputBindingKey key = Key;
        InputBindingNative.Require(NativeMethods.acacia_input_binding_reset((IntPtr)(&key)));
    }

    public InputRebind StartRebind(in InputRebindOptions options = default)
    {
        RequireValid();
        return InputSession.Current.StartRebind(this, options);
    }

    public bool Equals(InputBindingSlot other) => Key.ActionId == other.Key.ActionId &&
        (Key.ActionId == 0 || (Key.UserIndex == other.Key.UserIndex && Key.SchemeId == other.Key.SchemeId &&
        Key.BindingId == other.Key.BindingId && Key.Part == other.Key.Part &&
        (Key.BindingId != 0 || Key.Index == other.Key.Index)));
    public override bool Equals(object? other) => other is InputBindingSlot slot && Equals(slot);
    public override int GetHashCode() => Key.ActionId == 0 ? 0 :
        HashCode.Combine(Key.UserIndex, Key.ActionId, Key.SchemeId, Key.BindingId, Key.Part, Key.BindingId == 0 ? Key.Index : 0);
    public static bool operator ==(InputBindingSlot left, InputBindingSlot right) => left.Equals(right);
    public static bool operator !=(InputBindingSlot left, InputBindingSlot right) => !left.Equals(right);

    private InputBindingState State => TryState(out var state) ? state
        : throw new InvalidOperationException("Input binding slot is no longer valid.");
    internal void RequireValid() { if (!IsValid) throw new InvalidOperationException("Input binding slot is no longer valid."); }
    private unsafe bool TryState(out InputBindingState state)
    {
        InputBindingKey key = Key;
        InputBindingState value = default;
        bool valid = key.ActionId != 0 && NativeMethods.acacia_input_binding_get_state((IntPtr)(&key), (IntPtr)(&value)) == StatusCode.Ok;
        state = value;
        return valid;
    }
}

public readonly partial struct InputAction<T>
{
    public unsafe int BindingCount(ControlScheme scheme)
    {
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        fixed (byte* ptr = name)
        {
            int count = NativeMethods.acacia_input_binding_count(_user.Index, RequireId(), (IntPtr)ptr, name.Length);
            if (count < 0) throw new InvalidOperationException("Input action or user is no longer valid.");
            return count;
        }
    }

    public InputBindingSlot Binding(ControlScheme scheme, int index = 0) => Binding(scheme, InputCompositePart.None, index);

    public unsafe InputBindingSlot Binding(ControlScheme scheme, InputCompositePart part, int index = 0)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        EnumGuards.ThrowIfUndefined(part, nameof(part));
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        InputBindingKey key = default;
        fixed (byte* ptr = name)
        {
            InputBindingNative.Require(NativeMethods.acacia_input_binding_resolve(_user.Index, RequireId(),
                (IntPtr)ptr, name.Length, (uint)index, (byte)part, (IntPtr)(&key)));
        }
        return new(key);
    }
}

internal static class InputBindingNative
{
    internal static void Require(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input binding operation failed", status));
    }
}
