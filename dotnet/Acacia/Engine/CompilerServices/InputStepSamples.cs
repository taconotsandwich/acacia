using System.ComponentModel;
using Acacia.Engine.Input;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// One fixed step of one map, as the generated <c>FixedStep</c> events read
/// it to build their frames. Valid only while the event's invoker runs.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public readonly ref struct InputStepSamples
{
    // Sorted by action id, as the native side writes them.
    private readonly ReadOnlySpan<FixedActionSample> _samples;
    private readonly ReadOnlySpan<byte> _payload;

    internal InputStepSamples(uint tick, ReadOnlySpan<FixedActionSample> samples, ReadOnlySpan<byte> payload)
    {
        Tick = tick;
        _samples = samples;
        _payload = payload;
    }

    /// <summary>The fixed step's tick, <see cref="Time.FixedTickCount"/> as the 32-bit input sequence.</summary>
    public uint Tick { get; }

    /// <summary>
    /// The button state of <paramref name="actionId"/> over the step; released and unpressed when the map lacks it.
    /// </summary>
    public InputButtonState Button(ulong actionId)
    {
        int index = IndexOf(actionId);
        if (index < 0)
            return default;
        ref readonly FixedActionSample sample = ref _samples[index];
        return new InputButtonState(sample.ButtonFlags, sample.PressCount);
    }

    /// <summary>
    /// The value of <paramref name="actionId"/> at the end of the step, summed
    /// over it for delta controls; the default when the map lacks the action
    /// or its value is not a <typeparamref name="T"/>.
    /// </summary>
    public T Read<T>(ulong actionId, InputValueType<T> type)
    {
        int index = IndexOf(actionId);
        if (index < 0)
            return default!;
        ref readonly FixedActionSample sample = ref _samples[index];
        ref readonly ControlValue value = ref sample.Value;
        ReadOnlySpan<byte> payload =
            value.ValueType == 255 ? _payload.Slice(sample.PayloadOffset, value.PayloadLen) : ReadOnlySpan<byte>.Empty;
        InputValue inputValue = InputValue.FromNative(
            value.ValueType,
            value.ValueF0,
            value.ValueF1,
            value.ValueF2,
            value.ValueF3,
            value.ValueF4,
            value.ValueF5,
            value.ValueF6,
            value.CustomTypeId,
            value.CustomSchemaHash,
            payload,
            value.CustomActuated != 0
        );
        return type.TryRead(inputValue, out T result) ? result : default!;
    }

    private int IndexOf(ulong actionId)
    {
        int low = 0;
        int high = _samples.Length - 1;
        while (low <= high)
        {
            int mid = low + ((high - low) >> 1);
            ulong id = _samples[mid].ActionId;
            if (id == actionId)
                return mid;
            if (id < actionId)
                low = mid + 1;
            else
                high = mid - 1;
        }
        return -1;
    }
}
