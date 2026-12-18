namespace Acacia.Engine.Input;

/// <summary>A local player. Index 0 is the primary user, which always exists.</summary>
public readonly partial struct InputUser : IEquatable<InputUser>
{
    // The index plus one, so default(InputUser) names no user.
    private readonly int _slot;

    internal InputUser(int index) => _slot = index + 1;

    /// <summary>The user's stable index: 0 is the primary user, and default(InputUser) has -1.</summary>
    public int Index => _slot - 1;

    /// <summary>Whether the user exists. default(InputUser) and removed users are invalid.</summary>
    public bool IsValid
    {
        get
        {
            if (_slot <= 0)
                return false;
            byte valid = NativeMethods.acacia_input_user_is_valid(Index);
            InputGuards.RequireBoolByte(valid, nameof(IsValid));
            return valid != 0;
        }
    }

    /// <summary>Whether this is the primary user.</summary>
    public bool IsPrimary => _slot == 1;

    public PlatformUserId PlatformUser => new(NativeMethods.acacia_input_user_platform_user(RequireIndex()));

    public ControlScheme Scheme =>
        ControlScheme.FromName(Input.ReadNativeString(RequireIndex(), NativeMethods.acacia_input_active_scheme));

    public event InputSchemeChangedHandler SchemeChanged
    {
        add => SchemeChangedDispatcher.Register(new InputUser(RequireIndex()), value);
        remove => SchemeChangedDispatcher.Unregister(this, value);
    }

    public unsafe IReadOnlyList<InputDevice> PairedDevices
    {
        get
        {
            int index = RequireIndex();
            int count = NativeMethods.acacia_input_paired_devices(index, IntPtr.Zero, 0);
            if (count <= 0)
                return Array.Empty<InputDevice>();
            uint[] ids = new uint[count];
            fixed (uint* ptr = ids)
            {
                if (NativeMethods.acacia_input_paired_devices(index, (IntPtr)ptr, count) != count)
                    throw new InvalidOperationException("Paired input devices changed while reading.");
            }
            return Array.AsReadOnly(Array.ConvertAll(ids, Input.ReadDevice));
        }
    }

    public unsafe bool OpenBindingPanel()
    {
        byte opened = 0;
        var status = NativeMethods.acacia_input_open_binding_panel(RequireIndex(), (IntPtr)(&opened));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input binding panel failed", status));
        return opened != 0;
    }

    public void Pair(InputDevice device) => ChangePair(device, true);

    public void Unpair(InputDevice device) => ChangePair(device, false);

    private void ChangePair(InputDevice device, bool pair)
    {
        int index = RequireIndex();
        if (!device.Layout.IsValid)
            throw new ArgumentException("Input device is default.", nameof(device));
        StatusCode status = pair
            ? NativeMethods.acacia_input_pair_device(index, device.Id.Value)
            : NativeMethods.acacia_input_unpair_device(index, device.Id.Value);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input device pairing change failed", status));
    }

    private int RequireIndex() =>
        _slot > 0 ? Index : throw new InvalidOperationException("Input user is default; take users from Input.");

    /// <summary>
    /// Activates <paramref name="map"/> for this user until the returned context is popped or the
    /// script session ends. Contexts resolve from the highest priority down, and equal priorities
    /// resolve the newest first; <paramref name="blocking"/> decides what lower contexts still see.
    /// </summary>
    public InputContext PushContext(
        InputActionMap map,
        int priority = 0,
        InputBlocking blocking = InputBlocking.BoundControls
    )
    {
        if (_slot <= 0)
            throw new InvalidOperationException("Input user is default; take users from Input.");
        InputGuards.RequireName(map.Name, nameof(map));
        if (!EnumGuards.IsDefined(blocking))
            throw new ArgumentOutOfRangeException(nameof(blocking), blocking, "Invalid input blocking mode.");
        return InputSession.Current.PushContext(Index, map, priority, blocking);
    }

    /// <summary>
    /// Copies retained intents after a user-local sequence, oldest first, without consuming them.
    /// Returns the available count; at most destination.Length entries are written.
    /// Retention is bounded, so slow readers can miss overwritten entries.
    /// </summary>
    public int ReadTrace(ulong since, Span<InputIntent> destination)
    {
        if (_slot <= 0)
            throw new InvalidOperationException("Input user is default; take users from Input.");
        return InputIntentReads.Trace(Index, since, destination);
    }

    public bool Equals(InputUser other) => _slot == other._slot;

    public override bool Equals(object? obj) => obj is InputUser other && Equals(other);

    public override int GetHashCode() => _slot;

    public static bool operator ==(InputUser left, InputUser right) => left.Equals(right);

    public static bool operator !=(InputUser left, InputUser right) => !left.Equals(right);

    public override string ToString() => _slot > 0 ? $"InputUser({Index})" : "InputUser(none)";

    public InputUserBindings Bindings => new(new InputUser(RequireIndex()));
    public event InputRebindHandler RebindFinished
    {
        add => InputEventSubscription.Add(RequireIndex(), InputHandlerEvent.RebindFinished, value);
        remove => InputEventSubscription.Remove(Index, InputHandlerEvent.RebindFinished, value);
    }

    public void Rumble(float lowFrequency, float highFrequency, TimeSpan duration)
    {
        int user = RequireIndex();
        if (!float.IsFinite(lowFrequency) || lowFrequency is < 0 or > 1)
            throw new ArgumentOutOfRangeException(nameof(lowFrequency));
        if (!float.IsFinite(highFrequency) || highFrequency is < 0 or > 1)
            throw new ArgumentOutOfRangeException(nameof(highFrequency));
        if (duration < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(duration));
        StatusCode status = NativeMethods.acacia_input_user_rumble(
            user,
            lowFrequency,
            highFrequency,
            duration.TotalSeconds
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input rumble failed", status));
    }

    public void StopRumble()
    {
        StatusCode status = NativeMethods.acacia_input_user_stop_rumble(RequireIndex());
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input rumble stop failed", status));
    }
}
