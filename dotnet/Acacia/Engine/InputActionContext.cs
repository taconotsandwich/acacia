namespace Acacia.Engine;

/// <summary>Context delivered to input action callbacks.</summary>
public readonly struct InputActionContext
{
    internal InputActionContext(InputAction action, ActionEvent evt)
        : this(action, evt, ReadOnlySpan<byte>.Empty)
    {
    }

    internal InputActionContext(InputAction action, ActionEvent evt, ReadOnlySpan<byte> payloadBuffer)
    {
        InputGuards.RequireActionPhase(evt.Phase, nameof(evt));
        InputGuards.RequireBoolByte(evt.CustomActuated, nameof(evt));
        InputGuards.RequireFinite(evt.Timestamp, nameof(evt));
        if (evt.Timestamp < 0.0)
            throw new ArgumentOutOfRangeException(nameof(evt), evt.Timestamp, "Input event timestamp must be non-negative.");
        Action = action;
        Phase = evt.Phase;
        ReadOnlySpan<byte> payload = SlicePayload(payloadBuffer, evt.PayloadOffset, evt.PayloadLen);
        Value = InputValue.FromNative(
            evt.ValueType,
            evt.ValueF0,
            evt.ValueF1,
            evt.ValueF2,
            evt.ValueF3,
            evt.ValueF4,
            evt.ValueF5,
            evt.ValueF6,
            evt.CustomTypeId,
            evt.CustomSchemaHash,
            payload,
            evt.CustomActuated != 0);
        Timestamp = TimeSpan.FromSeconds(evt.Timestamp);
        Frame = evt.Frame;
    }

    public InputAction Action { get; }
    public ActionPhase Phase { get; }
    public InputValue Value { get; }
    public TimeSpan Timestamp { get; }
    public ulong Frame { get; }

    private static ReadOnlySpan<byte> SlicePayload(ReadOnlySpan<byte> payloadBuffer, int offset, int length)
    {
        if (length == 0)
            return ReadOnlySpan<byte>.Empty;
        if (offset < 0 || length < 0 || offset > payloadBuffer.Length || length > payloadBuffer.Length - offset)
            throw new ArgumentOutOfRangeException(nameof(length), length, "Input payload range is outside the provided buffer.");

        return payloadBuffer.Slice(offset, length);
    }
}

/// <summary>Context delivered to typed input action callbacks.</summary>
public readonly struct InputActionContext<T>
{
    private readonly InputActionContext _context;

    internal InputActionContext(InputAction<T> action, InputActionContext context)
    {
        Action = action;
        _context = context;
    }

    public InputAction<T> Action { get; }
    public ActionPhase Phase => _context.Phase;
    public InputValue RawValue => _context.Value;
    public TimeSpan Timestamp => _context.Timestamp;
    public ulong Frame => _context.Frame;

    /// <summary>The typed callback value, or the default value for <typeparamref name="T"/> when unavailable.</summary>
    public T Value => ReadValueOrDefault();

    /// <summary>Attempts to read the callback value using the action's value schema.</summary>
    public bool TryRead(out T value) => Action.ValueType.TryRead(_context.Value, out value);

    /// <summary>Reads the callback value, returning <paramref name="defaultValue"/> when unavailable.</summary>
    public T ReadValueOrDefault(T defaultValue = default!)
    {
        return TryRead(out T value) ? value : defaultValue;
    }
}
