namespace Acacia.Engine.Input;

/// <summary>
/// One drained native action event, decoded and checked; scripts see it as <see cref="InputActionContext{T}"/>.
/// </summary>
internal readonly struct InputActionContext
{
    internal InputActionContext(InputAction action, ActionEvent evt)
        : this(action, evt, ReadOnlySpan<byte>.Empty) { }

    internal InputActionContext(InputAction action, ActionEvent evt, ReadOnlySpan<byte> payloadBuffer)
    {
        InputGuards.RequireActionPhase(evt.Phase, nameof(evt));
        InputGuards.RequireBoolByte(evt.CustomActuated, nameof(evt));
        RuntimeReferenceGuards.RequireFinite(evt.Timestamp, nameof(evt));
        if (evt.Timestamp < 0.0)
            throw new ArgumentOutOfRangeException(
                nameof(evt),
                evt.Timestamp,
                "Input event timestamp must be non-negative."
            );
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
            evt.CustomActuated != 0
        );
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
            throw new ArgumentOutOfRangeException(
                nameof(length),
                length,
                "Input payload range is outside the provided buffer."
            );

        return payloadBuffer.Slice(offset, length);
    }
}

/// <summary>What an input action event handler receives.</summary>
public readonly struct InputActionContext<T>
{
    private readonly InputActionContext _context;

    internal InputActionContext(InputAction<T> action, InputActionContext context)
    {
        Action = action;
        _context = context;
    }

    /// <summary>The action, for the user the event belongs to.</summary>
    public InputAction<T> Action { get; }

    /// <summary>The phase the action entered; for <c>Actuated</c>, the action's current phase.</summary>
    public ActionPhase Phase => _context.Phase;

    /// <summary>The untyped value the event carries.</summary>
    public InputValue RawValue => _context.Value;

    /// <summary>The input time of the frame the event happened in.</summary>
    public TimeSpan Timestamp => _context.Timestamp;

    /// <summary>The input frame the event happened in.</summary>
    public ulong Frame => _context.Frame;

    /// <summary>The typed event value, or the default value for <typeparamref name="T"/> when unavailable.</summary>
    public T Value => ReadValueOrDefault();

    /// <summary>Attempts to read the event value using the action's value schema.</summary>
    public bool TryRead(out T value) => Action.ValueType.TryRead(_context.Value, out value);

    /// <summary>Reads the event value, returning <paramref name="defaultValue"/> when unavailable.</summary>
    public T ReadValueOrDefault(T defaultValue = default!)
    {
        return TryRead(out T value) ? value : defaultValue;
    }
}
