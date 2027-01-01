namespace Acacia.Engine.Input;

/// <summary>A snapshot of an input action's state at a specific point in time.</summary>
public readonly struct InputIntent
{
    /// <summary>The action that generated this entry.</summary>
    public ActionId ActionId { get; }

    /// <summary>The action phase when this entry was recorded.</summary>
    public ActionPhase Phase { get; }

    /// <summary>The action value captured by this entry.</summary>
    public InputValue Value { get; }

    /// <summary>The input time this entry was recorded at, in seconds.</summary>
    public double Timestamp { get; }

    /// <summary>The input frame number when this entry was recorded.</summary>
    public ulong Frame { get; }

    /// <summary>User-local sequence; pass it to ReadTrace to read later entries.</summary>
    public ulong Sequence { get; }

    /// <summary>The event-time device, or null when an injected snapshot has no device.</summary>
    public InputDeviceId? DeviceId { get; }

    internal InputIntent(IntentEntry entry)
        : this(entry, ReadOnlySpan<byte>.Empty) { }

    internal InputIntent(IntentEntry entry, ReadOnlySpan<byte> payloadBuffer)
    {
        InputGuards.RequireActionPhase(entry.Phase, nameof(entry));
        InputGuards.RequireBoolByte(entry.HasDevice, nameof(entry));
        InputGuards.RequireBoolByte(entry.CustomActuated, nameof(entry));
        RuntimeReferenceGuards.RequireFinite(entry.Timestamp, nameof(entry));
        if (entry.Timestamp < 0.0)
            throw new ArgumentOutOfRangeException(
                nameof(entry),
                entry.Timestamp,
                "Input intent timestamp must be non-negative."
            );
        ActionId = new(entry.ActionId);
        Phase = entry.Phase;
        ReadOnlySpan<byte> payload = SlicePayload(payloadBuffer, entry.PayloadOffset, entry.PayloadLen);
        Value = InputValue.FromNative(
            entry.ValueType,
            entry.ValueF0,
            entry.ValueF1,
            entry.ValueF2,
            entry.ValueF3,
            entry.ValueF4,
            entry.ValueF5,
            entry.ValueF6,
            entry.CustomTypeId,
            entry.CustomSchemaHash,
            payload,
            entry.CustomActuated != 0
        );
        Timestamp = entry.Timestamp;
        Frame = entry.Frame;
        Sequence = entry.Sequence;
        DeviceId = entry.HasDevice != 0 ? new InputDeviceId(entry.DeviceId) : null;
    }

    private static ReadOnlySpan<byte> SlicePayload(ReadOnlySpan<byte> payloadBuffer, int offset, int length)
    {
        if (offset == -1 && length == 0)
            return ReadOnlySpan<byte>.Empty;
        if (offset < 0 || length < 0 || offset > payloadBuffer.Length || length > payloadBuffer.Length - offset)
            throw new ArgumentOutOfRangeException(
                nameof(length),
                length,
                "Input payload range is outside the provided buffer."
            );
        if (length == 0)
            return ReadOnlySpan<byte>.Empty;

        return payloadBuffer.Slice(offset, length);
    }
}
