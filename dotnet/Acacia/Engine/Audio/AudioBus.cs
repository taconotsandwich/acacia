namespace Acacia.Engine.Audio;

/// <summary>Typed handle to an audio mixer bus.</summary>
public sealed class AudioBus : IEquatable<AudioBus>
{
    internal AudioBus(AudioBusId id) => Id = id;

    /// <summary>Stable generated bus identifier.</summary>
    public AudioBusId Id { get; }

    /// <summary>
    /// Install or clear one of eight gain, effect-parameter or send modulators. Pause freezes phase; mute, solo and
    /// absent sends do not. Gain modulation follows clock automation and precedes snapshots, VCA and ducking.
    /// </summary>
    internal unsafe AudioModulation? SetModulator(int slot, AudioModulator? modulator)
    {
        AudioModulator.ValidateSlot(slot);
        FfiAudioModulator value = modulator?.ToNative() ?? default;
        FfiAudioModulatorHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_set_modulator(Id.Value, (uint)slot, (IntPtr)(&value), (IntPtr)(&handle)),
            "Modulator change failed"
        );
        return AudioModulation.FromNative(handle);
    }

    /// <summary>Read the current installation handle, or null for an empty slot.</summary>
    public unsafe AudioModulation? GetModulator(int slot)
    {
        AudioModulator.ValidateSlot(slot);
        FfiAudioModulatorHandle value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_get_modulator(Id.Value, (uint)slot, (IntPtr)(&value)),
            "Modulator read failed"
        );
        return AudioModulation.FromNative(value);
    }

    internal void ResetCost() =>
        AudioInterop.Check(NativeMethods.acacia_audio_mixer_reset_bus_cost(Id.Value), "Audio bus cost reset failed");

    internal unsafe AudioBusCpuCost Cost
    {
        get
        {
            FfiAudioBusCpuCost value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_get_bus_cost(Id.Value, (IntPtr)(&value)),
                "Audio bus cost read failed"
            );
            return new AudioBusCpuCost(
                new(
                    value.ExclusiveAvgMicros,
                    value.ExclusiveMaxMicros,
                    value.ExclusiveWindow,
                    value.ExclusiveMeasurements
                ),
                new(
                    value.InclusiveAvgMicros,
                    value.InclusiveMaxMicros,
                    value.InclusiveWindow,
                    value.InclusiveMeasurements
                )
            );
        }
    }

    public unsafe ulong EffectLatencyFrames
    {
        get
        {
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_bus_get_effect_latency_frames(Id.Value, (IntPtr)(&frames)),
                "Audio effect latency read failed"
            );
            return frames;
        }
    }

    public unsafe string Path => AudioInterop.ReadText(Id.Value, NativeMethods.acacia_audio_mixer_get_bus_path);

    private unsafe FfiAudioBusInfo Info
    {
        get
        {
            FfiAudioBusInfo info;
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_get_bus_info(Id.Value, (IntPtr)(&info)),
                "Audio bus metadata read failed"
            );
            return info;
        }
    }

    public AudioBus? Parent
    {
        get
        {
            FfiAudioBusInfo info = Info;
            return (info.Flags & 1) != 0 ? AudioMixer.GetBus(new AudioBusId(info.Parent)) : null;
        }
    }

    public AudioVca? Vca
    {
        get
        {
            FfiAudioBusInfo info = Info;
            return (info.Flags & 2) != 0 ? new AudioVca(info.Vca) : null;
        }
    }

    private unsafe FfiAudioBusMeter Meter
    {
        get
        {
            FfiAudioBusMeter meter;
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_get_bus_meter(Id.Value, (IntPtr)(&meter)),
                "Audio bus meter read failed"
            );
            return meter;
        }
    }

    public unsafe int ChannelCount => checked((int)Meter.Channels);

    public unsafe float PeakLevel
    {
        get
        {
            FfiAudioBusMeter meter = Meter;
            float peak = 0f;
            for (int channel = 0; channel < meter.Channels; channel++)
                peak = MathF.Max(peak, meter.Peak[channel]);
            return peak;
        }
    }

    public unsafe float RmsLevel
    {
        get
        {
            FfiAudioBusMeter meter = Meter;
            float squares = 0f;
            for (int channel = 0; channel < meter.Channels; channel++)
                squares += meter.Rms[channel] * meter.Rms[channel];
            return MathF.Sqrt(squares / Math.Max(meter.Channels, 1u));
        }
    }

    public unsafe float GetPeakLevel(int channel)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(channel);
        FfiAudioBusMeter meter = Meter;
        ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(channel, checked((int)meter.Channels));
        return meter.Peak[channel];
    }

    public unsafe float GetRmsLevel(int channel)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(channel);
        FfiAudioBusMeter meter = Meter;
        ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(channel, checked((int)meter.Channels));
        return meter.Rms[channel];
    }

    /// <summary>Linear bus volume, where 1.0 is unity gain.</summary>
    public float Volume
    {
        get
        {
            float volume = NativeMethods.acacia_audio_mixer_get_bus_volume(Id.Value);
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
            return volume;
        }
        set => FadeVolumeTo(value, AudioFade.Immediate);
    }

    public void FadeVolumeTo(float volume, AudioFade fade)
    {
        AudioGuards.RequireParameter(
            float.IsFinite(volume) && volume >= 0,
            "volume",
            "must be finite and non-negative"
        );
        AudioGuards.RequireParameter(
            float.IsFinite(fade.Seconds) && fade.Seconds >= 0,
            "fade",
            "must be finite and non-negative"
        );
        AudioGuards.RequireFade(fade, nameof(fade));
        StatusCode status = NativeMethods.acacia_audio_mixer_set_bus_volume(
            Id.Value,
            volume,
            AudioVoice.SecondsToMilliseconds(fade.Seconds),
            (byte)fade.Shape
        );
        if (status != StatusCode.Ok)
            throw AudioException.Failure("Audio bus volume change failed", status);
    }

    /// <summary>Bus volume in decibels. Values at or below -80 dB are silent.</summary>
    public float VolumeDb
    {
        get => LinearToDb(Volume);
        set => Volume = DbToLinear(value);
    }

    /// <summary>Whether this bus is muted.</summary>
    public bool Muted
    {
        get => AudioGuards.ReadBoolByte(NativeMethods.acacia_audio_mixer_get_bus_muted(Id.Value), nameof(Muted));
        set
        {
            StatusCode status = NativeMethods.acacia_audio_mixer_set_bus_muted(Id.Value, value ? (byte)1 : (byte)0);
            if (status != StatusCode.Ok)
                throw AudioException.Failure("Audio bus mute change failed", status);
        }
    }

    /// <summary>
    /// Include this bus, its descendants, incoming audio paths, and returns in the solo set. Other voices keep
    /// advancing; mute and pause still apply.
    /// </summary>
    public bool Soloed
    {
        get =>
            AudioInterop.ReadBool(
                NativeMethods.acacia_audio_mixer_get_bus_soloed(Id.Value),
                "Audio bus solo read failed"
            );
        set =>
            AudioInterop.Check(
                NativeMethods.acacia_audio_mixer_set_bus_soloed(Id.Value, value ? (byte)1 : (byte)0),
                "Audio bus solo change failed"
            );
    }

    /// <summary>Whether playback routed through this bus is paused.</summary>
    public bool Paused
    {
        get => AudioGuards.ReadBoolByte(NativeMethods.acacia_audio_mixer_get_bus_paused(Id.Value), nameof(Paused));
        set
        {
            StatusCode status = NativeMethods.acacia_audio_mixer_set_bus_paused(Id.Value, value ? (byte)1 : (byte)0);
            if (status != StatusCode.Ok)
                throw AudioException.Failure("Audio bus pause change failed", status);
        }
    }

    /// <summary>
    /// Give this bus an HDR window, or clear it with null. A window change keeps the reduction it holds. A runtime
    /// update clears every window.
    /// </summary>
    public void SetHdr(AudioHdrConfig? config)
    {
        AudioInterop.Check(
            NativeMethods.acacia_audio_mix_set_bus_hdr(
                Id.Value,
                config is null ? (byte)0 : (byte)1,
                config?.ThresholdDb ?? 0f,
                config?.Ratio ?? 0f,
                config?.AttackSeconds ?? 0f,
                config?.ReleaseSeconds ?? 0f,
                (byte)(config?.ReleaseMode ?? default)
            ),
            "HDR window change failed"
        );
    }

    public int EffectCount
    {
        get
        {
            int count = NativeMethods.acacia_audio_bus_get_effect_count(Id.Value);
            if (count < 0)
                throw AudioException.Failure("Audio effect count read failed");
            return count;
        }
    }

    internal unsafe AudioEffect AddEffect(AudioEffectKind type)
    {
        if (!EnumGuards.IsDefined(type))
            throw new ArgumentOutOfRangeException(nameof(type));
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_add_effect(Id.Value, (byte)type, (IntPtr)(&handle)),
            "Audio effect creation failed"
        );
        return new AudioEffect(handle);
    }

    public unsafe AudioEffect GetEffect(int slot)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(slot);
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_get_effect(Id.Value, (uint)slot, (IntPtr)(&handle)),
            "Audio effect lookup failed"
        );
        return new AudioEffect(handle);
    }

    internal unsafe AudioEffect AddEffect(AudioProcessor processor)
    {
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_add_processor(Id.Value, processor.Id, (IntPtr)(&handle)),
            "Audio processor effect creation failed"
        );
        return new AudioEffect(handle);
    }

    internal void SetSend(AudioBus target, float level, AudioSendTap tap = AudioSendTap.PostFader)
    {
        ArgumentNullException.ThrowIfNull(target);
        AudioGuards.RequireParameter(
            float.IsFinite(level) && level >= 0,
            "send",
            "invalid send, cycle, or send capacity exhausted"
        );
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_set_send(
                Id.Value,
                target.Id.Value,
                level,
                tap == AudioSendTap.PreFader ? (byte)1 : (byte)0
            ),
            "Audio send change failed"
        );
    }

    internal void ApplyPreset(AudioPreset preset)
    {
        ArgumentNullException.ThrowIfNull(preset);
        using var scope = new AudioPresetScope(preset, bus: true);
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_apply_preset(Id.Value, scope.Pointer),
            "Audio bus preset application failed"
        );
    }

    internal AudioEffectLoadState PresetLoadState
    {
        get
        {
            int state = NativeMethods.acacia_audio_bus_get_preset_load_state(Id.Value);
            if (state < 0 || state > (int)AudioEffectLoadState.Failed)
                throw AudioException.Failure("Audio bus preset state read failed");
            return (AudioEffectLoadState)state;
        }
    }

    internal string PresetLoadError =>
        AudioInterop.ReadText(Id.Value, (bus, buffer, capacity) =>
            NativeMethods.acacia_audio_bus_get_preset_error(bus, buffer, capacity)
        );

    public float GetSendLevel(AudioBus target, AudioSendTap tap = AudioSendTap.PostFader)
    {
        ArgumentNullException.ThrowIfNull(target);
        float level = NativeMethods.acacia_audio_bus_get_send(
            Id.Value,
            target.Id.Value,
            tap == AudioSendTap.PreFader ? (byte)1 : (byte)0
        );
        if (!float.IsFinite(level))
            throw AudioException.Failure("Audio send read failed");
        return level;
    }

    internal void RemoveSend(AudioBus target, AudioSendTap tap = AudioSendTap.PostFader)
    {
        ArgumentNullException.ThrowIfNull(target);
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_remove_send(
                Id.Value,
                target.Id.Value,
                tap == AudioSendTap.PreFader ? (byte)1 : (byte)0
            ),
            "Audio send removal failed"
        );
    }

    internal unsafe void SetSidechain(AudioBus key, AudioSidechain settings)
    {
        ArgumentNullException.ThrowIfNull(key);
        FfiAudioSidechain ffi = settings.ToNative();
        AudioInterop.Check(
            NativeMethods.acacia_audio_bus_set_sidechain(Id.Value, key.Id.Value, (IntPtr)(&ffi)),
            "Audio sidechain change failed"
        );
    }

    internal void ClearSidechain() =>
        AudioInterop.Check(NativeMethods.acacia_audio_bus_clear_sidechain(Id.Value), "Audio sidechain removal failed");

    public bool Equals(AudioBus? other) => other is not null && Id == other.Id;

    public override bool Equals(object? obj) => obj is AudioBus other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(AudioBus? left, AudioBus? right) => left?.Equals(right) ?? right is null;

    public static bool operator !=(AudioBus? left, AudioBus? right) => !(left == right);

    private static float LinearToDb(float value) => value <= 0.0001f ? -80f : 20f * MathF.Log10(value);

    private static float DbToLinear(float value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        if (value <= -80f)
            return 0f;

        float linear = MathF.Pow(10f, value / 20f);
        AudioGuards.RequireNonNegative(linear, nameof(value));
        return linear;
    }
}
