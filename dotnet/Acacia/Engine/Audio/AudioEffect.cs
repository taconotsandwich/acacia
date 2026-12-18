namespace Acacia.Engine.Audio;

public readonly partial record struct AudioEffect
{
    private readonly FfiAudioEffectHandle _handle;

    public override string ToString() =>
        $"AudioEffect {{ TargetKind = {(AudioEffectTargetKind)_handle.TargetKind}, TargetId = {_handle.TargetId}, Slot "
        + $"= {_handle.Slot}, Generation = {_handle.Generation} }}";

    internal AudioEffect(FfiAudioEffectHandle handle)
    {
        if (handle.Generation == 0 || handle.Slot > int.MaxValue || handle.TargetKind > 1)
            throw new ArgumentException("Audio effect handle is malformed.", nameof(handle));
        _handle = handle;
    }

    public AudioEffectTargetKind TargetKind => (AudioEffectTargetKind)RequireHandle().TargetKind;
    public unsafe ulong LatencyFrames
    {
        get
        {
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_get_latency_frames(RequireHandle(), (IntPtr)(&frames)),
                "Audio effect latency read failed"
            );
            return frames;
        }
    }

    public ulong Generation => RequireHandle().Generation;

    /// <summary>Stable storage slot; use Position for the current processing order.</summary>
    public int Slot => (int)RequireHandle().Slot;

    /// <summary>Zero-based processing position among the occupied effects.</summary>
    public int Position
    {
        get
        {
            int position = NativeMethods.acacia_audio_effect_get_position(RequireHandle());
            if (position < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect position read failed"));
            return position;
        }
    }

    /// <summary>Reorder without changing this handle or resetting processing state.</summary>
    public void MoveTo(int position)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(position);
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_move(RequireHandle(), (uint)position),
            "Audio effect move failed"
        );
    }

    public AudioBus Bus =>
        TargetKind == AudioEffectTargetKind.Bus
            ? AudioMixer.GetBus(new AudioBusId(_handle.TargetId))
            : throw new InvalidOperationException("This effect belongs to a voice.");
    public AudioVoice Voice =>
        TargetKind == AudioEffectTargetKind.Voice
            ? new AudioVoice(_handle.TargetId)
            : throw new InvalidOperationException("This effect belongs to a bus.");

    internal FfiAudioEffectHandle RequireHandle()
    {
        if (_handle.Generation == 0)
            throw new InvalidOperationException("Audio effect handle is empty.");
        return _handle;
    }

    public AudioEffectKind Kind
    {
        get
        {
            int kind = NativeMethods.acacia_audio_effect_get_kind(RequireHandle());
            if (kind < 0 || kind > byte.MaxValue || !EnumGuards.IsDefined((AudioEffectKind)kind))
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect kind read failed"));
            return (AudioEffectKind)kind;
        }
    }

    public void SetParameter(int index, float value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param(RequireHandle(), (uint)index, value),
            "Audio effect parameter change failed"
        );
    }

    public float GetParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        float value = NativeMethods.acacia_audio_effect_get_param(RequireHandle(), (uint)index);
        if (!float.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe("Audio effect parameter read failed"));
        return value;
    }

    public unsafe AudioBusId? Sidechain
    {
        get
        {
            uint bus;
            int result = NativeMethods.acacia_audio_effect_get_sidechain(RequireHandle(), (IntPtr)(&bus));
            return result switch
            {
                0 => null,
                1 => new AudioBusId(bus),
                _ => throw new InvalidOperationException(NativeErrors.Describe("Audio effect sidechain read failed")),
            };
        }
        set =>
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_set_sidechain(
                    RequireHandle(),
                    value.HasValue ? (byte)1 : (byte)0,
                    value?.Value ?? 0
                ),
                "Audio effect sidechain change failed"
            );
    }

    public bool Bypass
    {
        get
        {
            byte value = NativeMethods.acacia_audio_effect_get_bypass(RequireHandle());
            if (value > 1)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect bypass read failed"));
            return value != 0;
        }
        set =>
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_set_bypass(RequireHandle(), value ? (byte)1 : (byte)0),
                "Audio effect bypass change failed"
            );
    }

    public AudioEffectLoadState LoadState
    {
        get
        {
            int state = NativeMethods.acacia_audio_effect_get_load_state(RequireHandle());
            if (state < 0 || state > (int)AudioEffectLoadState.Failed)
                throw new InvalidOperationException(NativeErrors.Describe("Audio effect load state read failed"));
            return (AudioEffectLoadState)state;
        }
    }

    public string LoadError
    {
        get
        {
            var handle = RequireHandle();
            return AudioInterop.ReadText(handle.TargetId, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_effect_get_error(handle, buffer, capacity)
            );
        }
    }

    internal void ResetCost() =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_reset_cost(RequireHandle()),
            "Audio effect cost reset failed"
        );

    internal unsafe AudioCpuCost Cost
    {
        get
        {
            FfiAudioCpuCost value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_get_cost(RequireHandle(), (IntPtr)(&value)),
                "Audio effect cost read failed"
            );
            return new AudioCpuCost(value.AvgMicros, value.MaxMicros, value.Window, value.Measurements);
        }
    }

    public void SetImpulseResponse(AudioClipAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_impulse_response(RequireHandle(), clip.Handle),
            "Audio impulse response change failed"
        );
    }

    public void Remove() =>
        AudioInterop.Check(NativeMethods.acacia_audio_effect_remove(RequireHandle()), "Audio effect removal failed");

    public int ParameterCount
    {
        get
        {
            int count = NativeMethods.acacia_audio_effect_get_param_count(RequireHandle());
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio parameter count read failed"));
            return count;
        }
    }

    public unsafe AudioEffectParameterInfo GetParameterInfo(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        var handle = RequireHandle();
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_info(handle, (uint)index, (IntPtr)(&info)),
            "Audio parameter description read failed"
        );
        string name = AudioInterop.ReadText(handle.TargetId, (_, buffer, capacity) =>
            NativeMethods.acacia_audio_effect_get_param_name(handle, (uint)index, buffer, capacity)
        );
        return AudioEffectParameterInfo.FromNative(
            name,
            in info,
            info.Shape == 3 ? GetDataParameter(index, true) : default
        );
    }

    public void SetIntegerParameter(int index, int value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param_int(RequireHandle(), (uint)index, value),
            "Audio integer parameter change failed"
        );
    }

    public unsafe int GetIntegerParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        int value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_int(RequireHandle(), (uint)index, (IntPtr)(&value)),
            "Audio integer parameter read failed"
        );
        return value;
    }

    public void SetBooleanParameter(int index, bool value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param_bool(RequireHandle(), (uint)index, value ? (byte)1 : (byte)0),
            "Audio boolean parameter change failed"
        );
    }

    public unsafe bool GetBooleanParameter(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        byte value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_bool(RequireHandle(), (uint)index, (IntPtr)(&value)),
            "Audio boolean parameter read failed"
        );
        return value != 0;
    }

    public unsafe void SetDataParameter(int index, ReadOnlySpan<byte> value)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        if (value.Length > 65_536)
            throw new ArgumentOutOfRangeException(nameof(value), "Audio parameter data exceeds 65536 bytes.");
        fixed (byte* data = value)
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_set_param_data(
                    RequireHandle(),
                    (uint)index,
                    (IntPtr)data,
                    value.Length
                ),
                "Audio data parameter change failed"
            );
    }

    /// <returns>The required byte count. An undersized destination is left untouched.</returns>
    public unsafe int ReadDataParameter(int index, Span<byte> destination, bool defaultValue = false)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        fixed (byte* data = destination)
        {
            int length = NativeMethods.acacia_audio_effect_get_param_data(
                RequireHandle(),
                (uint)index,
                defaultValue ? (byte)1 : (byte)0,
                (IntPtr)data,
                destination.Length
            );
            if (length < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio data parameter read failed"));
            return length;
        }
    }

    public byte[] GetDataParameter(int index, bool defaultValue = false)
    {
        int length = ReadDataParameter(index, Span<byte>.Empty, defaultValue);
        byte[] data = new byte[length];
        if (ReadDataParameter(index, data, defaultValue) != length)
            throw new InvalidOperationException("Audio parameter data changed during the read.");
        return data;
    }
}
