namespace Acacia.Engine.Audio;

public readonly partial record struct AudioEffect
{
    private readonly FfiAudioEffectHandle _handle;

    public override string ToString() =>
        $"AudioEffect {{ {(_handle.TargetKind == 0 ? "Bus" : "Voice")} = {_handle.TargetId}, Slot = {_handle.Slot}, "
        + $"Generation = {_handle.Generation} }}";

    internal AudioEffect(FfiAudioEffectHandle handle)
    {
        if (handle.Generation == 0 || handle.Slot > int.MaxValue || handle.TargetKind > 1)
            throw new ArgumentException("Audio effect handle is malformed.", nameof(handle));
        _handle = handle;
    }

    public AudioEffectTargetKind TargetKind
    {
        get
        {
            var handle = RequireHandle();
            return handle.TargetKind == 0
                ? new AudioEffectTargetKind.Bus(new AudioBusId(handle.TargetId))
                : new AudioEffectTargetKind.Voice(new AudioVoiceId(handle.TargetId));
        }
    }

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

    /// <summary>Zero-based processing position among the occupied effects.</summary>
    public int Position
    {
        get
        {
            int position = NativeMethods.acacia_audio_effect_get_position(RequireHandle());
            if (position < 0)
                throw AudioException.Failure("Audio effect position read failed");
            return position;
        }
    }

    public AudioBus Bus =>
        RequireHandle().TargetKind == 0
            ? AudioMixer.GetBus(new AudioBusId(_handle.TargetId))
            : throw new InvalidOperationException("This effect belongs to a voice.");
    public AudioVoice Voice =>
        RequireHandle().TargetKind == 1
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
                throw AudioException.Failure("Audio effect kind read failed");
            return (AudioEffectKind)kind;
        }
    }

    public void SetParameter(AudioEffectParameterId parameter, float value)
    {
        RequireParameterValue(float.IsFinite(value));
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param(RequireHandle(), parameter.RequireCode(), value),
            "Audio effect parameter change failed"
        );
    }

    public float GetParameter(AudioEffectParameterId parameter)
    {
        float value = NativeMethods.acacia_audio_effect_get_param(RequireHandle(), parameter.RequireCode());
        if (!float.IsFinite(value))
            throw AudioException.Failure("Audio effect parameter read failed");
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
                _ => throw AudioException.Failure("Audio effect sidechain read failed"),
            };
        }
    }

    internal void SetSidechain(AudioBusId? value) =>
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_sidechain(
                RequireHandle(),
                value.HasValue ? (byte)1 : (byte)0,
                value?.Value ?? 0
            ),
            "Audio effect sidechain change failed"
        );

    public bool Bypass
    {
        get
        {
            byte value = NativeMethods.acacia_audio_effect_get_bypass(RequireHandle());
            if (value > 1)
                throw AudioException.Failure("Audio effect bypass read failed");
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
            var handle = RequireHandle();
            return AudioEffectLoadState.FromNative(NativeMethods.acacia_audio_effect_get_load_state(handle), () =>
                AudioInterop.ReadText(handle.TargetId, (_, buffer, capacity) =>
                    NativeMethods.acacia_audio_effect_get_error(handle, buffer, capacity)
                )
            ) ?? throw AudioException.Failure("Audio effect load state read failed");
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

    internal void Remove() =>
        AudioInterop.Check(NativeMethods.acacia_audio_effect_remove(RequireHandle()), "Audio effect removal failed");

    /// <summary>
    /// Every parameter of the effect, in the order of its parameter enum. A custom effect lists the ones its processor
    /// declares.
    /// </summary>
    public AudioEffectParameterId[] Parameters
    {
        get
        {
            AudioEffectKind kind = Kind;
            int count = NativeMethods.acacia_audio_effect_get_param_count(RequireHandle());
            if (count < 0)
                throw AudioException.Failure("Audio parameter count read failed");
            return AudioEffectParameterId.All(kind, count);
        }
    }

    /// <summary>The parameter called <paramref name="name"/>, or null when the effect has no such one.</summary>
    public AudioEffectParameterId? FindParameter(string name)
    {
        ArgumentException.ThrowIfNullOrEmpty(name);
        foreach (AudioEffectParameterId parameter in Parameters)
        {
            if (ReadParameterName(parameter) == name)
                return parameter;
        }
        return null;
    }

    private string ReadParameterName(AudioEffectParameterId parameter)
    {
        FfiAudioEffectHandle handle = RequireHandle();
        return AudioInterop.ReadText(handle.TargetId, (_, buffer, capacity) =>
            NativeMethods.acacia_audio_effect_get_param_name(handle, parameter.RequireCode(), buffer, capacity)
        );
    }

    public unsafe AudioEffectParameterInfo GetParameterInfo(AudioEffectParameterId parameter)
    {
        var handle = RequireHandle();
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_info(handle, parameter.RequireCode(), (IntPtr)(&info)),
            "Audio parameter description read failed"
        );
        string name = ReadParameterName(parameter);
        return AudioEffectParameterInfo.FromNative(
            name,
            in info,
            info.Shape == 3 ? GetDataParameter(parameter, true) : default
        );
    }

    public void SetIntegerParameter(AudioEffectParameterId parameter, int value)
    {
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param_int(RequireHandle(), parameter.RequireCode(), value),
            "Audio integer parameter change failed"
        );
    }

    public unsafe int GetIntegerParameter(AudioEffectParameterId parameter)
    {
        int value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_int(RequireHandle(), parameter.RequireCode(), (IntPtr)(&value)),
            "Audio integer parameter read failed"
        );
        return value;
    }

    public void SetBooleanParameter(AudioEffectParameterId parameter, bool value)
    {
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_set_param_bool(
                RequireHandle(),
                parameter.RequireCode(),
                value ? (byte)1 : (byte)0
            ),
            "Audio boolean parameter change failed"
        );
    }

    public unsafe bool GetBooleanParameter(AudioEffectParameterId parameter)
    {
        byte value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_effect_get_param_bool(
                RequireHandle(),
                parameter.RequireCode(),
                (IntPtr)(&value)
            ),
            "Audio boolean parameter read failed"
        );
        return value != 0;
    }

    public unsafe void SetDataParameter(AudioEffectParameterId parameter, ReadOnlySpan<byte> value)
    {
        RequireParameterValue(value.Length <= 65_536);
        fixed (byte* data = value)
            AudioInterop.Check(
                NativeMethods.acacia_audio_effect_set_param_data(
                    RequireHandle(),
                    parameter.RequireCode(),
                    (IntPtr)data,
                    value.Length
                ),
                "Audio data parameter change failed"
            );
    }

    /// <returns>The required byte count. An undersized destination is left untouched.</returns>
    public unsafe int ReadDataParameter(
        AudioEffectParameterId parameter,
        Span<byte> destination,
        bool defaultValue = false
    )
    {
        fixed (byte* data = destination)
        {
            int length = NativeMethods.acacia_audio_effect_get_param_data(
                RequireHandle(),
                parameter.RequireCode(),
                defaultValue ? (byte)1 : (byte)0,
                (IntPtr)data,
                destination.Length
            );
            if (length < 0)
                throw AudioException.Failure("Audio data parameter read failed");
            return length;
        }
    }

    public byte[] GetDataParameter(AudioEffectParameterId parameter, bool defaultValue = false)
    {
        int length = ReadDataParameter(parameter, Span<byte>.Empty, defaultValue);
        byte[] data = new byte[length];
        if (ReadDataParameter(parameter, data, defaultValue) != length)
            throw new InvalidOperationException("Audio parameter data changed during the read.");
        return data;
    }

    private static void RequireParameterValue(bool valid) =>
        AudioGuards.RequireParameter(
            valid,
            "effect parameter",
            "parameter type mismatch, non-finite value, or oversized data"
        );
}
