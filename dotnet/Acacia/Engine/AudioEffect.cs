namespace Acacia.Engine;

public readonly record struct AudioEffect
{
    private readonly AudioBusId _bus;
    private readonly int _encodedSlot;

    internal AudioEffect(AudioBusId bus, int slot)
    {
        _bus = bus;
        _encodedSlot = checked(slot + 1);
    }

    public AudioBus Bus { get { _ = RequireSlot(); return AudioMixer.GetBus(_bus); } }
    public int Slot => RequireSlot();

    private int RequireSlot()
    {
        if (_encodedSlot == 0)
            throw new InvalidOperationException("Audio effect handle is empty.");
        return _encodedSlot - 1;
    }

    public AudioEffectType Type
    {
        get
        {
            int kind = NativeMethods.acacia_audio_bus_get_effect_type(_bus.Value, (uint)RequireSlot());
            if (kind < 0 || kind > (int)AudioEffectType.Custom)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect type read failed"));
            return (AudioEffectType)kind;
        }
    }

    public void SetParameter(int index, float value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        AudioInterop.Check(NativeMethods.acacia_audio_bus_set_effect_param(_bus.Value,
            (uint)RequireSlot(), (uint)index, value), "Audio effect parameter change failed");
    }

    public float GetParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        float value = NativeMethods.acacia_audio_bus_get_effect_param(_bus.Value, (uint)RequireSlot(), (uint)index);
        if (!float.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe("Audio effect parameter read failed"));
        return value;
    }

    public bool Bypass
    {
        get
        {
            byte value = NativeMethods.acacia_audio_bus_get_effect_bypass(_bus.Value, (uint)RequireSlot());
            if (value > 1)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect bypass read failed"));
            return value != 0;
        }
        set => AudioInterop.Check(NativeMethods.acacia_audio_bus_set_effect_bypass(_bus.Value,
            (uint)RequireSlot(), value ? (byte)1 : (byte)0), "Audio effect bypass change failed");
    }

    public AudioEffectLoadState LoadState
    {
        get
        {
            int state = NativeMethods.acacia_audio_bus_get_effect_load_state(_bus.Value, (uint)RequireSlot());
            if (state < 0 || state > (int)AudioEffectLoadState.Failed)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect load state read failed"));
            return (AudioEffectLoadState)state;
        }
    }

    public string LoadError
    {
        get
        {
            uint bus = _bus.Value;
            uint slot = (uint)RequireSlot();
            return AudioInterop.ReadText(bus, (id, buffer, capacity) =>
                NativeMethods.acacia_audio_bus_get_effect_error(id, slot, buffer, capacity));
        }
    }

    public unsafe AudioCpuCost Cost
    {
        get
        {
            FfiAudioCpuCost value;
            AudioInterop.Check(NativeMethods.acacia_audio_bus_get_effect_cost(_bus.Value,
                (uint)RequireSlot(), (IntPtr)(&value)), "Audio effect cost read failed");
            return new AudioCpuCost(value.AvgMicros, value.MaxMicros);
        }
    }

    public void SetImpulseResponse(AudioAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        AudioInterop.Check(NativeMethods.acacia_audio_bus_set_impulse_response(_bus.Value,
            (uint)RequireSlot(), clip.Handle), "Audio impulse response change failed");
    }

    public void Remove() => AudioInterop.Check(NativeMethods.acacia_audio_bus_remove_effect(
        _bus.Value, (uint)RequireSlot()), "Audio effect removal failed");
}


public enum AudioEffectLoadState
{
    Ready = 0,
    NeedsImpulse = 1,
    Loading = 2,
    Failed = 3,
}
