namespace Acacia.Engine.Input;

/// <summary>
/// One user's handle to an input action with an editor-declared value type.
/// Handles come from generated controls and read by id, with no lookup.
/// </summary>
public readonly partial struct InputAction<T> : IEquatable<InputAction<T>>
{
    private readonly InputUser _user;
    private readonly string? _path;
    private readonly InputValueType<T> _valueType;

    internal InputAction(InputUser user, ulong id, string path, InputValueType<T> valueType)
    {
        _user = user;
        Id = new(id);
        _path = path;
        _valueType = valueType;
    }

    /// <summary>The user this handle reads for.</summary>
    public InputUser User => _user;

    /// <summary>The xxh64 of the action's key.</summary>
    public ActionId Id { get; }

    /// <summary>The action path, such as "Gameplay/Jump"; for logs and display only.</summary>
    public string Path => _path ?? string.Empty;

    /// <summary>The same action for the same user, reading its untyped value.</summary>
    public InputAction<InputValue> Untyped => new(_user, Id.Value, Path, _valueType.AsUntyped());

    /// <summary>The editor-declared value schema for this action.</summary>
    public InputValueType<T> ValueType => _valueType;

    /// <summary>Whether this handle names an action and a user that exists.</summary>
    public bool IsValid => Id.Value != 0UL && _user.IsValid;

    /// <summary>Raised when the action's interaction begins: a press, or a value leaving zero.</summary>
    public event InputActionHandler<T> Started
    {
        add => InputCallbackDispatcher.Subscribe(this, InputHandlerEvent.Started, value);
        remove => InputCallbackDispatcher.Unsubscribe(this, InputHandlerEvent.Started, value);
    }

    /// <summary>
    /// Raised once when the action's interaction completes: on the press for a
    /// plain button, when the hold time is reached for a hold.
    /// </summary>
    public event InputActionHandler<T> Performed
    {
        add => InputCallbackDispatcher.Subscribe(this, InputHandlerEvent.Performed, value);
        remove => InputCallbackDispatcher.Unsubscribe(this, InputHandlerEvent.Performed, value);
    }

    /// <summary>
    /// Raised on every frame that ends with the action actuated, after that
    /// frame's phase events, whatever the action's phase.
    /// </summary>
    public event InputActionHandler<T> Actuated
    {
        add => InputCallbackDispatcher.Subscribe(this, InputHandlerEvent.Actuated, value);
        remove => InputCallbackDispatcher.Unsubscribe(this, InputHandlerEvent.Actuated, value);
    }

    /// <summary>Raised on release, a return to zero, or when the action's map stops being active.</summary>
    public event InputActionHandler<T> Canceled
    {
        add => InputCallbackDispatcher.Subscribe(this, InputHandlerEvent.Canceled, value);
        remove => InputCallbackDispatcher.Unsubscribe(this, InputHandlerEvent.Canceled, value);
    }

    /// <summary>Whether the action is currently actuated.</summary>
    public bool IsActuated => InputActionReads.IsActuated(UserIndex, RequireId());

    /// <summary>The current phase of the action lifecycle.</summary>
    public ActionPhase Phase => InputActionReads.Phase(UserIndex, RequireId());

    /// <summary>How many seconds the action has been in its current phase.</summary>
    public double PhaseDuration => InputActionReads.PhaseDuration(UserIndex, RequireId());

    /// <summary>The current untyped value of the action.</summary>
    public InputValue RawValue =>
        InputActionReads.ReadValue(
            UserIndex,
            RequireId(),
            Path,
            _valueType.Kind,
            _valueType.TypeId,
            _valueType.SchemaHash
        );

    /// <summary>The current typed value, or the default value for <typeparamref name="T"/> when unavailable.</summary>
    public T Value => ReadValueOrDefault();

    /// <summary>Attempts to read the current action value using this action's value schema.</summary>
    public bool TryRead(out T value) => _valueType.TryRead(RawValue, out value);

    /// <summary>Reads the current action value, returning <paramref name="defaultValue"/> when unavailable.</summary>
    public T ReadValueOrDefault(T defaultValue = default!)
    {
        return TryRead(out T value) ? value : defaultValue;
    }

    /// <summary>Whether the action was performed within the last <paramref name="seconds"/>.</summary>
    public bool WasPerformedWithin(double seconds) =>
        InputActionReads.WasPerformedWithin(UserIndex, RequireId(), seconds);

    /// <summary>Whether the action was canceled within the last <paramref name="seconds"/>.</summary>
    public bool WasCanceledWithin(double seconds) =>
        InputActionReads.WasCanceledWithin(UserIndex, RequireId(), seconds);

    /// <summary>How many times the action was pressed within the last <paramref name="seconds"/>.</summary>
    public int PressCount(double seconds) => InputActionReads.PressCount(UserIndex, RequireId(), seconds);

    /// <summary>
    /// Copies the action's intents of the last <paramref name="seconds"/> into <paramref name="destination"/> and
    /// returns how many there are, which may be more than fit.
    /// </summary>
    public int ReadHistory(Span<InputIntent> destination, double seconds) =>
        InputActionReads.ReadHistory(UserIndex, RequireId(), destination, seconds);

    public bool Equals(InputAction<T> other) => Id == other.Id && _user == other._user;

    public override bool Equals(object? obj) => obj is InputAction<T> other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(Id, _user);

    public static bool operator ==(InputAction<T> left, InputAction<T> right) => left.Equals(right);

    public static bool operator !=(InputAction<T> left, InputAction<T> right) => !left.Equals(right);

    public override string ToString() => Path;

    private int UserIndex => _user.Index;

    internal ulong RequireId()
    {
        if (Id.Value == 0UL || _user.Index < 0)
            throw new InvalidOperationException(
                "Input action handle is default; take handles from generated controls."
            );
        return Id.Value;
    }

    public unsafe int BindingCount(ControlScheme scheme)
    {
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(scheme.Name);
        fixed (byte* ptr = name)
        {
            int count = NativeMethods.acacia_input_binding_count(_user.Index, RequireId(), (IntPtr)ptr, name.Length);
            if (count < 0)
                throw InputErrors.LastFailure("Input binding count failed");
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

    /// <summary>
    /// The user's processor overrides for the action: its sensitivity, invert and dead zone
    /// settings, the defaults until <see cref="SetProcessorOverrides"/> sets them.
    /// </summary>
    /// <exception cref="BindingException">The action or the user is no longer valid.</exception>
    public unsafe InputProcessorOverrides ProcessorOverrides
    {
        get
        {
            FfiInputProcessorOverrides native = default;
            InputBindingNative.Require(
                NativeMethods.acacia_input_processor_overrides_get(_user.Index, RequireId(), (IntPtr)(&native))
            );
            return InputProcessorOverrides.FromNative(native);
        }
    }

    /// <summary>
    /// Sets the user's processor overrides for the action, applied over its authored processors
    /// from the next input frame. They save and load with the user's binding overrides, and the
    /// defaults remove them.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A scale is not finite and above zero, or a deadzone is not from zero up to one.
    /// </exception>
    /// <exception cref="BindingException">The action or the user is no longer valid.</exception>
    public void SetProcessorOverrides(InputProcessorOverrides overrides)
    {
        FfiInputProcessorOverrides native = overrides.ToNative();
        InputBindingNative.Require(
            NativeMethods.acacia_input_processor_overrides_set(_user.Index, RequireId(), native)
        );
    }
}
