namespace Acacia.Engine;

/// <summary>The untyped identity of one input action. It carries no user and reads nothing.</summary>
public readonly struct InputAction : IEquatable<InputAction>
{
    private readonly string? _path;

    internal InputAction(ulong id, string path, InputValueKind valueKind)
    {
        Id = id;
        _path = path;
        ValueKind = valueKind;
    }

    /// <summary>The xxh64 of the action key.</summary>
    public ulong Id { get; }

    /// <summary>The action path, such as "Gameplay/Jump"; for logs and display only.</summary>
    public string Path => _path ?? string.Empty;

    /// <summary>The value shape declared for this action.</summary>
    public InputValueKind ValueKind { get; }

    public bool Equals(InputAction other) => Id == other.Id;

    public override bool Equals(object? obj) => obj is InputAction other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(InputAction left, InputAction right) => left.Equals(right);

    public static bool operator !=(InputAction left, InputAction right) => !left.Equals(right);

    public override string ToString() => Path;
}

/// <summary>
/// One user's handle to an input action with an editor-declared value type.
/// Handles come from generated controls and read by id, with no lookup.
/// </summary>
public readonly struct InputAction<T>
{
    private readonly InputUser _user;
    private readonly InputAction _action;
    private readonly InputValueType<T> _valueType;

    internal InputAction(InputUser user, ulong id, string path, InputValueType<T> valueType)
    {
        _user = user;
        _action = new InputAction(id, path, valueType.Kind);
        _valueType = valueType;
    }

    /// <summary>The user this handle reads for.</summary>
    public InputUser User => _user;

    /// <summary>The untyped action identity.</summary>
    public InputAction Untyped => _action;

    /// <summary>The editor-declared value schema for this action.</summary>
    public InputValueType<T> ValueType => _valueType;

    /// <summary>Whether this handle names an action and a user that exists.</summary>
    public bool IsValid => _action.Id != 0UL && _user.IsValid;

    /// <summary>Whether the action is currently actuated.</summary>
    public bool IsActuated => InputActionReads.IsActuated(UserIndex, RequireId());

    /// <summary>Whether the action entered the Started phase this frame.</summary>
    public bool StartedThisFrame => InputActionReads.StartedThisFrame(UserIndex, RequireId());

    /// <summary>Whether the action entered the Performed phase this frame.</summary>
    public bool PerformedThisFrame => InputActionReads.PerformedThisFrame(UserIndex, RequireId());

    /// <summary>Whether the action entered the Canceled phase this frame.</summary>
    public bool CanceledThisFrame => InputActionReads.CanceledThisFrame(UserIndex, RequireId());

    /// <summary>The current phase of the action lifecycle.</summary>
    public ActionPhase Phase => InputActionReads.Phase(UserIndex, RequireId());

    /// <summary>How long the action has been in its current phase.</summary>
    public TimeSpan PhaseDuration => InputActionReads.PhaseDuration(UserIndex, RequireId());

    /// <summary>The current untyped value of the action.</summary>
    public InputValue RawValue => InputActionReads.ReadValue(
        UserIndex,
        RequireId(),
        _action.Path,
        _valueType.Kind,
        _valueType.TypeId,
        _valueType.SchemaHash);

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
    public bool WasPerformedWithin(TimeSpan window) =>
        InputActionReads.WasPerformedWithin(UserIndex, RequireId(), window);

    /// <summary>Returns true if the action was canceled within the given time window.</summary>
    public bool WasCanceledWithin(TimeSpan window) =>
        InputActionReads.WasCanceledWithin(UserIndex, RequireId(), window);

    /// <summary>Returns the number of presses that occurred within the given time window.</summary>
    public int PressCount(TimeSpan window) => InputActionReads.PressCount(UserIndex, RequireId(), window);

    /// <summary>Copies recent intent entries for this action into <paramref name="destination"/>.</summary>
    public int ReadHistory(Span<InputIntent> destination, TimeSpan window) =>
        InputActionReads.ReadHistory(UserIndex, RequireId(), destination, window);

    /// <summary>Registers a callback invoked when the action enters the Started phase.</summary>
    public IDisposable OnStarted(Action<InputActionContext<T>> callback) =>
        RegisterCallback(ActionPhase.Started, callback);

    /// <summary>Registers a callback invoked when the action enters the Performed phase.</summary>
    public IDisposable OnPerformed(Action<InputActionContext<T>> callback) =>
        RegisterCallback(ActionPhase.Performed, callback);

    /// <summary>Registers a callback invoked when the action enters the Canceled phase.</summary>
    public IDisposable OnCanceled(Action<InputActionContext<T>> callback) =>
        RegisterCallback(ActionPhase.Canceled, callback);

    private IDisposable RegisterCallback(ActionPhase phase, Action<InputActionContext<T>> callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        ulong actionId = RequireId();
        int user = UserIndex;
        InputAction<T> action = this;
        Action<ActionEvent, ReadOnlyMemory<byte>> nativeCallback = (evt, payload) =>
        {
            if (evt.IsActuated == 0 && evt.Phase == phase)
                callback(new InputActionContext<T>(action, new InputActionContext(action.Untyped, evt, payload.Span)));
        };
        InputCallbackDispatcher.Register(user, actionId, nativeCallback);
        return new InputActionCallbackSubscription(user, actionId, nativeCallback);
    }

    private int UserIndex => _user.Index;

    private ulong RequireId()
    {
        if (_action.Id == 0UL || _user.Index < 0)
            throw new InvalidOperationException("Input action handle is default; take handles from generated controls.");
        return _action.Id;
    }
}

internal sealed class InputActionCallbackSubscription : IDisposable
{
    private readonly int _user;
    private readonly ulong _actionId;
    private Action<ActionEvent, ReadOnlyMemory<byte>>? _callback;

    internal InputActionCallbackSubscription(int user, ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        _user = user;
        _actionId = actionId;
        _callback = callback;
    }

    public void Dispose()
    {
        Action<ActionEvent, ReadOnlyMemory<byte>>? callback = _callback;
        if (callback == null)
            return;

        InputCallbackDispatcher.Unregister(_user, _actionId, callback);
        _callback = null;
    }
}
