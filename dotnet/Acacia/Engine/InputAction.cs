namespace Acacia.Engine;

/// <summary>A stable handle to an input action, independent of the action's value shape.</summary>
public readonly struct InputAction
{
    internal InputAction(
        string path,
        InputValueKind valueKind,
        ulong customTypeId = 0UL,
        ulong customSchemaHash = 0UL)
    {
        Path = path;
        ValueKind = valueKind;
        CustomTypeId = customTypeId;
        CustomSchemaHash = customSchemaHash;
    }

    internal ulong Id => Input.FindActionCached(Path, ValueKind, CustomTypeId, CustomSchemaHash);

    /// <summary>Whether this handle refers to a valid action.</summary>
    public bool IsValid => Id != 0;

    /// <summary>The action path used by generated action code, such as "Gameplay/Jump".</summary>
    public string Path { get; }

    /// <summary>The expected value shape declared for this action.</summary>
    public InputValueKind ValueKind { get; }

    internal ulong CustomTypeId { get; }

    internal ulong CustomSchemaHash { get; }

    /// <summary>Whether the action is currently actuated.</summary>
    public bool IsActuated => NativeMethods.acacia_input_is_pressed(Id) != 0;

    /// <summary>Whether the action entered the Started phase this frame.</summary>
    public bool StartedThisFrame => NativeMethods.acacia_input_was_pressed(Id) != 0;

    /// <summary>Whether the action entered the Performed phase this frame.</summary>
    public bool PerformedThisFrame => NativeMethods.acacia_input_was_performed(Id) != 0;

    /// <summary>Whether the action entered the Canceled phase this frame.</summary>
    public bool CanceledThisFrame => NativeMethods.acacia_input_was_released(Id) != 0;

    /// <summary>The current phase of the action lifecycle.</summary>
    public ActionPhase Phase => NativeMethods.acacia_input_get_phase(Id);

    /// <summary>How long the action has been in its current phase.</summary>
    public TimeSpan PhaseDuration =>
        TimeSpan.FromSeconds(NativeMethods.acacia_input_phase_duration(Id));

    /// <summary>The current value of the action.</summary>
    public InputValue Value => ReadValue(ValueKind, CustomTypeId, CustomSchemaHash);

    /// <summary>Attempts to read the action as a button.</summary>
    public bool TryReadButton(out bool value) => Value.TryGetButton(out value);

    /// <summary>Attempts to read the action as a one-dimensional axis.</summary>
    public bool TryReadAxis(out float value) => Value.TryGetAxis(out value);

    /// <summary>Attempts to read the action as a two-dimensional vector.</summary>
    public bool TryReadVector2(out System.Numerics.Vector2 value) => Value.TryGetVector2(out value);

    /// <summary>Attempts to read the action as a three-dimensional vector.</summary>
    public bool TryReadVector3(out System.Numerics.Vector3 value) => Value.TryGetVector3(out value);

    /// <summary>Attempts to read the action as a quaternion.</summary>
    public bool TryReadQuaternion(out System.Numerics.Quaternion value) => Value.TryGetQuaternion(out value);

    /// <summary>Attempts to read the action as a spatial pose.</summary>
    public bool TryReadPose(out InputPose value) => Value.TryGetPose(out value);

    /// <summary>Returns true if the action was performed within the given time window.</summary>
    public bool WasPerformedWithin(TimeSpan window) =>
        NativeMethods.acacia_input_was_performed_within(Id, window.TotalSeconds) != 0;

    /// <summary>Returns true if the action was canceled within the given time window.</summary>
    public bool WasCanceledWithin(TimeSpan window) =>
        NativeMethods.acacia_input_was_released_within(Id, window.TotalSeconds) != 0;

    /// <summary>Returns the number of presses that occurred within the given time window.</summary>
    public int PressCount(TimeSpan window) =>
        checked((int)NativeMethods.acacia_input_press_count(Id, window.TotalSeconds));

    /// <summary>Copies recent intent entries for this action into <paramref name="destination"/>.</summary>
    public int ReadHistory(Span<InputIntent> destination, TimeSpan window)
    {
        ulong actionId = Id;
        int payloadRequired = 0;
        int count;
        unsafe
        {
            count = NativeMethods.acacia_input_read_history_with_payloads(
                actionId,
                window.TotalSeconds,
                IntPtr.Zero,
                0,
                IntPtr.Zero,
                0,
                (IntPtr)(&payloadRequired));
        }
        if (count <= 0 || destination.Length == 0)
            return count;

        int capacity = Math.Min(count, destination.Length);
        IntentEntry[] entries = new IntentEntry[capacity];
        byte[] payload = payloadRequired > 0 ? new byte[payloadRequired] : Array.Empty<byte>();
        unsafe
        {
            fixed (IntentEntry* ptr = entries)
            {
                if (payload.Length > 0)
                {
                    fixed (byte* payloadPtr = payload)
                    {
                        NativeMethods.acacia_input_read_history_with_payloads(
                            actionId,
                            window.TotalSeconds,
                            (IntPtr)ptr,
                            capacity,
                            (IntPtr)payloadPtr,
                            payload.Length,
                            (IntPtr)(&payloadRequired));
                    }
                }
                else
                {
                    NativeMethods.acacia_input_read_history_with_payloads(
                        actionId,
                        window.TotalSeconds,
                        (IntPtr)ptr,
                        capacity,
                        IntPtr.Zero,
                        0,
                        (IntPtr)(&payloadRequired));
                }
            }
        }

        for (int i = 0; i < capacity; i++)
            destination[i] = new InputIntent(entries[i], payload);
        return count;
    }

    /// <summary>Registers a callback invoked when the action enters the Started phase.</summary>
    public IDisposable OnStarted(Action<InputActionContext> callback) =>
        RegisterCallback(ActionPhase.Started, callback);

    /// <summary>Registers a callback invoked when the action enters the Performed phase.</summary>
    public IDisposable OnPerformed(Action<InputActionContext> callback) =>
        RegisterCallback(ActionPhase.Performed, callback);

    /// <summary>Registers a callback invoked when the action enters the Canceled phase.</summary>
    public IDisposable OnCanceled(Action<InputActionContext> callback) =>
        RegisterCallback(ActionPhase.Canceled, callback);

    private IDisposable RegisterCallback(ActionPhase phase, Action<InputActionContext> callback)
    {
        InputAction action = this;
        ulong actionId = Id;
        Action<ActionEvent, ReadOnlyMemory<byte>> nativeCallback = (evt, payload) =>
        {
            if (evt.Phase == phase)
                callback(new InputActionContext(action, evt, payload.Span));
        };
        InputCallbackDispatcher.Register(actionId, nativeCallback);
        return new InputActionCallbackSubscription(actionId, nativeCallback);
    }

    internal InputValue ReadValue(
        InputValueKind valueKind,
        ulong customTypeId = 0UL,
        ulong customSchemaHash = 0UL)
    {
        ulong actionId = Id;
        switch (valueKind)
        {
            case InputValueKind.None:
                return ReadTaggedValue(actionId);
            case InputValueKind.Button:
                return InputValue.FromButton(NativeMethods.acacia_input_get_value_bool(actionId) != 0);
            case InputValueKind.Axis:
                unsafe
                {
                    float value;
                    NativeMethods.acacia_input_get_value(actionId, (IntPtr)(&value));
                    return InputValue.FromAxis(value);
                }
            case InputValueKind.Vector2:
                unsafe
                {
                    Vec2 raw;
                    NativeMethods.acacia_input_get_value_vec2(actionId, (IntPtr)(&raw));
                    return InputValue.FromVector2(new System.Numerics.Vector2(raw.X, raw.Y));
                }
            case InputValueKind.Vector3:
            {
                InputValue value = ReadTaggedValue(actionId);
                return value.Kind == InputValueKind.Vector3
                    ? value
                    : InputValue.FromVector3(System.Numerics.Vector3.Zero);
            }
            case InputValueKind.Quaternion:
            {
                InputValue value = ReadTaggedValue(actionId);
                return value.Kind == InputValueKind.Quaternion
                    ? value
                    : InputValue.FromQuaternion(System.Numerics.Quaternion.Identity);
            }
            case InputValueKind.Pose:
            {
                InputValue value = ReadTaggedValue(actionId);
                return value.Kind == InputValueKind.Pose
                    ? value
                    : InputValue.FromPose(new InputPose(
                        System.Numerics.Vector3.Zero,
                        System.Numerics.Quaternion.Identity));
            }
            case InputValueKind.Custom:
                return ReadCustomValue(actionId, customTypeId, customSchemaHash);
            default:
                return InputValue.None;
        }
    }

    private static unsafe InputValue ReadTaggedValue(ulong actionId)
    {
        ControlValue value;
        StatusCode status = NativeMethods.acacia_input_get_value_tagged(actionId, (IntPtr)(&value));
        if (status != StatusCode.Ok)
            return InputValue.None;

        if (value.ValueType == 255)
        {
            ulong typeId = value.CustomTypeId != 0UL
                ? value.CustomTypeId
                : NativeMethods.acacia_input_action_value_type_id(actionId);
            ulong schemaHash = value.CustomSchemaHash != 0UL
                ? value.CustomSchemaHash
                : NativeMethods.acacia_input_action_value_schema_hash(actionId);
            return typeId == 0UL || schemaHash == 0UL
                ? InputValue.None
                : ReadCustomValue(actionId, typeId, schemaHash, value.CustomActuated != 0);
        }

        return InputValue.FromNative(
            value.ValueType,
            value.ValueF0,
            value.ValueF1,
            value.ValueF2,
            value.ValueF3,
            value.ValueF4,
            value.ValueF5,
            value.ValueF6);
    }

    private static unsafe InputValue ReadCustomValue(
        ulong actionId,
        ulong customTypeId,
        ulong customSchemaHash,
        bool? customActuated = null)
    {
        ulong typeId = customTypeId != 0UL
            ? customTypeId
            : NativeMethods.acacia_input_action_value_type_id(actionId);
        ulong schemaHash = customSchemaHash != 0UL
            ? customSchemaHash
            : NativeMethods.acacia_input_action_value_schema_hash(actionId);
        if (typeId == 0UL || schemaHash == 0UL)
            return InputValue.None;

        bool isActuated = customActuated ?? false;
        if (!customActuated.HasValue)
        {
            ControlValue tagged;
            StatusCode taggedStatus = NativeMethods.acacia_input_get_value_tagged(actionId, (IntPtr)(&tagged));
            if (taggedStatus == StatusCode.Ok && tagged.ValueType == 255)
                isActuated = tagged.CustomActuated != 0;
        }

        int required = 0;
        StatusCode status = NativeMethods.acacia_input_get_value_custom(
            actionId,
            typeId,
            schemaHash,
            IntPtr.Zero,
            0,
            (IntPtr)(&required));
        if (status != StatusCode.Ok)
            return InputValue.None;
        if (required == 0)
            return InputValue.FromCustom(typeId, schemaHash, isActuated, ReadOnlySpan<byte>.Empty);

        byte[] payload = new byte[required];
        fixed (byte* payloadPtr = payload)
        {
            status = NativeMethods.acacia_input_get_value_custom(
                actionId,
                typeId,
                schemaHash,
                (IntPtr)payloadPtr,
                payload.Length,
                (IntPtr)(&required));
        }
        return status == StatusCode.Ok
            ? InputValue.FromCustom(typeId, schemaHash, isActuated, payload)
            : InputValue.None;
    }
}

/// <summary>A stable handle to an input action with an editor-declared managed value type.</summary>
public readonly struct InputAction<T>
{
    private readonly InputAction _action;
    private readonly InputValueType<T> _valueType;

    internal InputAction(InputAction action, InputValueType<T> valueType)
    {
        _action = action;
        _valueType = valueType;
    }

    /// <summary>The untyped action handle.</summary>
    public InputAction Untyped => _action;

    /// <summary>The editor-declared value schema for this action.</summary>
    public InputValueType<T> ValueType => _valueType;

    /// <summary>Whether this handle refers to a valid action.</summary>
    public bool IsValid => _action.IsValid;

    /// <summary>The action path used by generated action code, such as "Gameplay/Jump".</summary>
    public string Path => _action.Path;

    /// <summary>The native storage class used by this action's value schema.</summary>
    public InputValueKind ValueKind => _action.ValueKind;

    /// <summary>Whether the action is currently actuated.</summary>
    public bool IsActuated => _action.IsActuated;

    /// <summary>Whether the action entered the Started phase this frame.</summary>
    public bool StartedThisFrame => _action.StartedThisFrame;

    /// <summary>Whether the action entered the Performed phase this frame.</summary>
    public bool PerformedThisFrame => _action.PerformedThisFrame;

    /// <summary>Whether the action entered the Canceled phase this frame.</summary>
    public bool CanceledThisFrame => _action.CanceledThisFrame;

    /// <summary>The current phase of the action lifecycle.</summary>
    public ActionPhase Phase => _action.Phase;

    /// <summary>How long the action has been in its current phase.</summary>
    public TimeSpan PhaseDuration => _action.PhaseDuration;

    /// <summary>The current untyped value of the action.</summary>
    public InputValue RawValue => _action.ReadValue(_valueType.Kind, _valueType.TypeId, _valueType.SchemaHash);

    /// <summary>The current typed value, or the default value for <typeparamref name="T"/> when unavailable.</summary>
    public T Value => ReadValueOrDefault();

    /// <summary>Attempts to read the current action value using this action's value schema.</summary>
    public bool TryRead(out T value) => _valueType.TryRead(RawValue, out value);

    /// <summary>Reads the current action value, returning <paramref name="defaultValue"/> when unavailable.</summary>
    public T ReadValueOrDefault(T defaultValue = default!)
    {
        return TryRead(out T value) ? value : defaultValue;
    }

    /// <summary>Returns true if the action was performed within the given time window.</summary>
    public bool WasPerformedWithin(TimeSpan window) => _action.WasPerformedWithin(window);

    /// <summary>Returns true if the action was canceled within the given time window.</summary>
    public bool WasCanceledWithin(TimeSpan window) => _action.WasCanceledWithin(window);

    /// <summary>Returns the number of presses that occurred within the given time window.</summary>
    public int PressCount(TimeSpan window) => _action.PressCount(window);

    /// <summary>Copies recent intent entries for this action into <paramref name="destination"/>.</summary>
    public int ReadHistory(Span<InputIntent> destination, TimeSpan window) =>
        _action.ReadHistory(destination, window);

    /// <summary>Registers a callback invoked when the action enters the Started phase.</summary>
    public IDisposable OnStarted(Action<InputActionContext<T>> callback)
    {
        InputAction<T> action = this;
        return _action.OnStarted(context => callback(new InputActionContext<T>(action, context)));
    }

    /// <summary>Registers a callback invoked when the action enters the Performed phase.</summary>
    public IDisposable OnPerformed(Action<InputActionContext<T>> callback)
    {
        InputAction<T> action = this;
        return _action.OnPerformed(context => callback(new InputActionContext<T>(action, context)));
    }

    /// <summary>Registers a callback invoked when the action enters the Canceled phase.</summary>
    public IDisposable OnCanceled(Action<InputActionContext<T>> callback)
    {
        InputAction<T> action = this;
        return _action.OnCanceled(context => callback(new InputActionContext<T>(action, context)));
    }
}

internal sealed class InputActionCallbackSubscription : IDisposable
{
    private readonly ulong _actionId;
    private Action<ActionEvent, ReadOnlyMemory<byte>>? _callback;

    internal InputActionCallbackSubscription(ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        _actionId = actionId;
        _callback = callback;
    }

    public void Dispose()
    {
        Action<ActionEvent, ReadOnlyMemory<byte>>? callback = _callback;
        if (callback == null)
            return;

        InputCallbackDispatcher.Unregister(_actionId, callback);
        _callback = null;
    }
}
