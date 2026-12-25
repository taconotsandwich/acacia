namespace Acacia.Engine.Audio;

/// <summary>Lightweight handle to one runtime audio voice.</summary>
public readonly partial struct AudioVoice : IEquatable<AudioVoice>
{
    internal AudioVoice(uint voiceId) => Id = AudioVoiceId.FromNative(voiceId);

    /// <summary>Runtime voice identifier.</summary>
    public AudioVoiceId Id { get; }

    /// <summary>
    /// Install or clear one of eight modulators, restarting its phase. Schedule playback in the future to configure
    /// slots before the first sample.
    /// </summary>
    public unsafe AudioModulation? SetModulator(int slot, AudioModulator? modulator)
    {
        AudioModulator.ValidateSlot(slot);
        FfiAudioModulator value = modulator?.ToNative() ?? default;
        ThrowIfInvalid();
        FfiAudioModulatorHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_modulator(
                Id.NativeValue,
                (uint)slot,
                (IntPtr)(&value),
                (IntPtr)(&handle)
            ),
            "Modulator change failed"
        );
        return AudioModulation.FromNative(handle);
    }

    /// <summary>Read the current installation handle, or null for an empty slot.</summary>
    public unsafe AudioModulation? GetModulator(int slot)
    {
        AudioModulator.ValidateSlot(slot);
        ThrowIfInvalid();
        FfiAudioModulatorHandle value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_get_modulator(Id.NativeValue, (uint)slot, (IntPtr)(&value)),
            "Modulator read failed"
        );
        return AudioModulation.FromNative(value);
    }

    /// <summary>
    /// Read or retune a live oscillator, preserving its phase. Other voice sources reject this operation.
    /// </summary>
    public unsafe AudioOscillatorOptions Oscillator
    {
        get
        {
            FfiAudioOscillatorOptions value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_oscillator(Id.NativeValue, (IntPtr)(&value)),
                "Oscillator read failed"
            );
            return AudioOscillatorOptions.From(value);
        }
        set
        {
            FfiAudioOscillatorOptions native = value.ToNative();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_oscillator(Id.NativeValue, (IntPtr)(&native)),
                "Oscillator change failed"
            );
        }
    }

    /// <summary>
    /// Set oscillator phase in [0, 1) cycles at the next command boundary. Scheduled and paused voices keep it until
    /// rendering resumes. Playback position and noise sequence are unchanged.
    /// </summary>
    public void ResetOscillatorPhase(double phase = 0)
    {
        if (!double.IsFinite(phase) || phase < 0 || phase >= 1)
            throw new ArgumentOutOfRangeException(nameof(phase));
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_reset_oscillator_phase(Id.NativeValue, phase),
            "Oscillator phase reset failed"
        );
    }

    /// <summary>Record after voice effects, gain and spatialization, before bus routing.</summary>
    public unsafe AudioRecording StartRecording(AudioRecordingOptions? options = null)
    {
        AudioRecordingOptions resolved = options ?? new AudioRecordingOptions();
        resolved.Validate();
        ThrowIfInvalid();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_start_recording(Id.NativeValue, resolved.MaxFrames, (IntPtr)(&handle)),
            "Voice recording failed"
        );
        return new AudioRecording(handle);
    }

    /// <summary>
    /// Subscribe after voice effects, gain and spatialization, before bus routing and latency compensation. Paused
    /// voices produce no frames.
    /// </summary>
    public unsafe AudioPcmSubscription SubscribePcm(AudioPcmOptions? options = null)
    {
        AudioPcmOptions resolved = options ?? new AudioPcmOptions();
        resolved.Validate();
        ThrowIfInvalid();
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_subscribe_pcm(Id.NativeValue, resolved.CapacityFrames, (IntPtr)(&handle)),
            "Voice PCM subscription failed"
        );
        return new AudioPcmSubscription(handle);
    }

    public unsafe ulong EffectLatencyFrames
    {
        get
        {
            ThrowIfInvalid();
            ulong frames;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_effect_latency_frames(Id.NativeValue, (IntPtr)(&frames)),
                "Audio effect latency read failed"
            );
            return frames;
        }
    }

    /// <summary>Whether this handle still points at a voice known to the audio runtime.</summary>
    public bool IsValid => State != AudioPlaybackState.Invalid;

    /// <summary>Whether this voice is currently audible or virtualized for possible future audibility.</summary>
    public bool IsPlaying => State is AudioPlaybackState.Playing or AudioPlaybackState.Virtualized;

    /// <summary>Source position in seconds of PCM consumed by the output, excluding device latency.</summary>
    public double Position
    {
        get
        {
            if (Id.IsEmpty)
                throw new InvalidOperationException("Audio voice handle is empty.");
            // Completion can race a caller's IsValid check. The monitor retains
            // its final position until game-side reconciliation removes it.
            double position = NativeMethods.acacia_audio_voice_get_position(Id.NativeValue);
            if (!double.IsFinite(position))
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice position is unavailable"));
            return position;
        }
    }

    /// <summary>Current playback state.</summary>
    public AudioPlaybackState State
    {
        get
        {
            if (Id.IsEmpty)
                return AudioPlaybackState.Invalid;

            var state = (AudioPlaybackState)NativeMethods.acacia_audio_voice_get_state(Id.NativeValue);
            EnumGuards.ThrowIfUndefined(state, nameof(State));
            return state;
        }
    }

    /// <summary>Stop this voice, optionally fading out over the given duration in seconds.</summary>
    public void Stop(float fadeSeconds = 0f) => Stop(AudioFade.Linear(fadeSeconds));

    public void Stop(AudioFade fade)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        uint fadeMs = SecondsToMilliseconds(fade.Seconds);
        ThrowIfInvalid();
        StatusCode status = NativeMethods.acacia_audio_voice_stop(Id.NativeValue, fadeMs, (byte)fade.Shape);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice stop failed", status));
    }

    /// <summary>Pause this voice.</summary>
    public void Pause()
    {
        ThrowIfInvalid();
        StatusCode status = NativeMethods.acacia_audio_voice_pause(Id.NativeValue);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice pause failed", status));
    }

    /// <summary>Resume this voice after a pause.</summary>
    public void Resume()
    {
        ThrowIfInvalid();
        StatusCode status = NativeMethods.acacia_audio_voice_resume(Id.NativeValue);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice resume failed", status));
    }

    public int EffectCount
    {
        get
        {
            ThrowIfInvalid();
            int count = NativeMethods.acacia_audio_voice_get_effect_count(Id.NativeValue);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice effect count read failed"));
            return count;
        }
    }

    public unsafe AudioEffect AddEffect(AudioEffectKind type)
    {
        if (!EnumGuards.IsDefined(type))
            throw new ArgumentOutOfRangeException(nameof(type));
        ThrowIfInvalid();
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_add_effect(Id.NativeValue, (byte)type, (IntPtr)(&handle)),
            "Audio voice effect creation failed"
        );
        return new AudioEffect(handle);
    }

    internal unsafe AudioEffect AddEffect(AudioProcessor processor)
    {
        ThrowIfInvalid();
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_add_processor(Id.NativeValue, processor.Id, (IntPtr)(&handle)),
            "Audio voice processor creation failed"
        );
        return new AudioEffect(handle);
    }

    public unsafe AudioEffect GetEffect(int slot)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(slot);
        ThrowIfInvalid();
        FfiAudioEffectHandle handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_get_effect(Id.NativeValue, (uint)slot, (IntPtr)(&handle)),
            "Audio voice effect lookup failed"
        );
        return new AudioEffect(handle);
    }

    public void ApplyPreset(AudioPreset preset)
    {
        ArgumentNullException.ThrowIfNull(preset);
        ThrowIfInvalid();
        using var scope = new AudioPresetScope(preset);
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_apply_preset(Id.NativeValue, scope.Pointer),
            "Audio voice preset application failed"
        );
    }

    public AudioEffectLoadState PresetLoadState
    {
        get
        {
            ThrowIfInvalid();
            int state = NativeMethods.acacia_audio_voice_get_preset_load_state(Id.NativeValue);
            if (state < 0 || state > (int)AudioEffectLoadState.Failed)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice preset state read failed"));
            return (AudioEffectLoadState)state;
        }
    }

    public string PresetLoadError
    {
        get
        {
            ThrowIfInvalid();
            return AudioInterop.ReadText(Id.NativeValue, (voice, buffer, capacity) =>
                NativeMethods.acacia_audio_voice_get_preset_error(voice, buffer, capacity)
            );
        }
    }

    public void KeyOff()
    {
        ThrowIfInvalid();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_key_off(Id.NativeValue), "Audio voice key-off failed");
    }

    public void SetSend(AudioBus target, float level, bool preFader = false)
    {
        ArgumentNullException.ThrowIfNull(target);
        AudioGuards.RequireNonNegative(level, nameof(level));
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_send(
                Id.NativeValue,
                target.Id.Value,
                level,
                preFader ? (byte)1 : (byte)0
            ),
            "Audio voice send change failed"
        );
    }

    public float GetSend(AudioBus target, bool preFader = false)
    {
        ArgumentNullException.ThrowIfNull(target);
        ThrowIfInvalid();
        float level = NativeMethods.acacia_audio_voice_get_send(
            Id.NativeValue,
            target.Id.Value,
            preFader ? (byte)1 : (byte)0
        );
        if (!float.IsFinite(level))
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice send read failed"));
        return level;
    }

    public void RemoveSend(AudioBus target, bool preFader = false)
    {
        ArgumentNullException.ThrowIfNull(target);
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_remove_send(Id.NativeValue, target.Id.Value, preFader ? (byte)1 : (byte)0),
            "Audio voice send removal failed"
        );
    }

    /// <summary>A monitor of this voice; dispose it when done.</summary>
    public unsafe AudioVoiceMonitor GetMonitor()
    {
        if (Id.IsEmpty)
            throw new InvalidOperationException("Audio voice handle is empty.");
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_monitor_acquire(Id.NativeValue, (IntPtr)(&handle)),
            "Audio voice monitor acquisition failed"
        );
        return new AudioVoiceMonitor(handle);
    }

    public unsafe void SetPlacement(AudioPlacement placement)
    {
        AudioGuards.RequirePlacement(placement, nameof(placement));
        ThrowIfInvalid();
        FfiAudioPlacement ffi = placement.ToFfi();
        TransformFrameCache.CommitPendingWrites();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_placement(Id.NativeValue, (IntPtr)(&ffi)),
            "Audio voice placement change failed"
        );
    }

    /// <summary>Per-voice linear volume override.</summary>
    public float Volume
    {
        get
        {
            ThrowIfInvalid();
            float volume = NativeMethods.acacia_audio_voice_get_volume(Id.NativeValue);
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
            return volume;
        }
        set => FadeVolumeTo(value, AudioFade.Immediate);
    }

    public void FadeVolumeTo(float volume, AudioFade fade)
    {
        AudioGuards.RequireNonNegative(volume, nameof(volume));
        AudioGuards.RequireFade(fade, nameof(fade));
        ThrowIfInvalid();
        StatusCode status = NativeMethods.acacia_audio_voice_set_volume(
            Id.NativeValue,
            volume,
            SecondsToMilliseconds(fade.Seconds),
            (byte)fade.Shape
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice volume change failed", status));
    }

    /// <summary>
    /// Coupled source speed and pitch multiplier, clamped to 1/16..4. Use Tempo and TransposeSemitones for independent
    /// control.
    /// </summary>
    public float PlaybackRate
    {
        get
        {
            ThrowIfInvalid();
            float playbackRate = NativeMethods.acacia_audio_voice_get_playback_rate(Id.NativeValue);
            AudioGuards.RequirePositive(playbackRate, nameof(PlaybackRate));
            return playbackRate;
        }
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            ThrowIfInvalid();
            StatusCode status = NativeMethods.acacia_audio_voice_set_playback_rate(Id.NativeValue, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Audio voice playback rate change failed", status)
                );
        }
    }

    /// <summary>Per-voice stereo pan, from -1.0 left to 1.0 right.</summary>
    public float Pan
    {
        get
        {
            ThrowIfInvalid();
            float pan = NativeMethods.acacia_audio_voice_get_pan(Id.NativeValue);
            AudioGuards.RequirePan(pan, nameof(Pan));
            return pan;
        }
        set
        {
            AudioGuards.RequirePan(value, nameof(value));
            ThrowIfInvalid();
            StatusCode status = NativeMethods.acacia_audio_voice_set_pan(Id.NativeValue, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice pan change failed", status));
        }
    }

    /// <summary>Move this voice to <paramref name="seconds"/> from the start of its clip.</summary>
    public void Seek(float seconds)
    {
        AudioGuards.RequireNonNegative(seconds, nameof(seconds));
        ThrowIfInvalid();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_seek(Id.NativeValue, seconds), "Audio voice seek failed");
    }

    /// <summary>
    /// The source frames this voice loops, or null for none. A region turns looping on; null turns it off.
    /// </summary>
    public unsafe AudioLoopRegion? LoopRegion
    {
        get
        {
            ThrowIfInvalid();
            ulong start,
                end;
            return NativeMethods.acacia_audio_voice_get_loop_region(
                Id.NativeValue,
                (IntPtr)(&start),
                (IntPtr)(&end)
            ) switch
            {
                1 => new AudioLoopRegion(start, end),
                0 => null,
                _ => throw new InvalidOperationException(NativeErrors.Describe("Audio voice loop region read failed")),
            };
        }
        set
        {
            if (value is { } region && region.Start >= region.End)
                throw new ArgumentOutOfRangeException(
                    nameof(value),
                    value,
                    "Audio loop region must be a non-empty frame range."
                );
            ThrowIfInvalid();
            byte hasRegion = value.HasValue ? (byte)1 : (byte)0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_loop_region(
                    Id.NativeValue,
                    hasRegion,
                    value?.Start ?? 0,
                    value?.End ?? 0
                ),
                "Audio voice loop region change failed"
            );
        }
    }

    /// <summary>Whether this voice loops. Turning looping on or off keeps the loop region.</summary>
    public bool Looping
    {
        get
        {
            ThrowIfInvalid();
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_voice_get_looping(Id.NativeValue),
                "Audio voice looping read failed"
            );
        }
        set
        {
            ThrowIfInvalid();
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_set_looping(Id.NativeValue, value ? (byte)1 : (byte)0),
                "Audio voice looping change failed"
            );
        }
    }

    /// <summary>Fade out at an absolute DSP sample or retained musical boundary.</summary>
    public void StopAt(AudioScheduledTime time, AudioFade fade)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        uint fadeMs = SecondsToMilliseconds(fade.Seconds);
        ThrowIfInvalid();
        var (kind, value) = time.Native;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_stop_at(Id.NativeValue, kind, value, fadeMs, (byte)fade.Shape),
            "Audio voice scheduled stop failed"
        );
    }

    public unsafe void SetCone(AudioCone? cone)
    {
        FfiAudioCone value = cone?.ToNative() ?? default;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_cone(Id.NativeValue, cone.HasValue ? (IntPtr)(&value) : IntPtr.Zero),
            "Audio voice cone change failed"
        );
    }

    public void SetOcclusion(AudioOcclusion occlusion)
    {
        occlusion.Validate();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_occlusion(Id.NativeValue, occlusion.Occlusion, occlusion.Obstruction),
            "Audio voice occlusion change failed"
        );
    }

    /// <summary>Add a listener path filter to the voice's manual occlusion; null clears it.</summary>
    public void SetListenerOcclusion(int listener, AudioOcclusion? occlusion)
    {
        if ((uint)listener >= 8)
            throw new ArgumentOutOfRangeException(nameof(listener));
        occlusion?.Validate();
        ThrowIfInvalid();
        AudioOcclusion value = occlusion.GetValueOrDefault();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_listener_occlusion(
                Id.NativeValue,
                (uint)listener,
                occlusion.HasValue ? (byte)1 : (byte)0,
                value.Occlusion,
                value.Obstruction
            ),
            "Audio listener occlusion change failed"
        );
    }

    public unsafe AudioOcclusion? GetListenerOcclusion(int listener)
    {
        if ((uint)listener >= 8)
            throw new ArgumentOutOfRangeException(nameof(listener));
        ThrowIfInvalid();
        float occlusion = 0,
            obstruction = 0;
        byte present = 0;
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_get_listener_occlusion(
                Id.NativeValue,
                (uint)listener,
                (IntPtr)(&occlusion),
                (IntPtr)(&obstruction),
                (IntPtr)(&present)
            ),
            "Audio listener occlusion read failed"
        );
        return present == 0 ? null : new AudioOcclusion { Occlusion = occlusion, Obstruction = obstruction };
    }

    /// <summary>Enable automatic physics queries, or clear their path filters with null.</summary>
    public unsafe void SetGeometryOcclusion(AudioGeometryOcclusion? options)
    {
        FfiAudioGeometryOcclusionOptions value = options?.ToNative() ?? default;
        ThrowIfInvalid();
        AudioInterop.Check(
            NativeMethods.acacia_audio_voice_set_geometry_occlusion(
                Id.NativeValue,
                options.HasValue ? (IntPtr)(&value) : IntPtr.Zero
            ),
            "Audio geometry occlusion change failed"
        );
    }

    public unsafe AudioGeometryOcclusionState? GeometryOcclusion
    {
        get
        {
            ThrowIfInvalid();
            FfiAudioGeometryOcclusionOptions options = default;
            byte status = 0,
                checkedListeners = 0,
                blockedListeners = 0,
                present = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_voice_get_geometry_occlusion(
                    Id.NativeValue,
                    (IntPtr)(&options),
                    (IntPtr)(&status),
                    (IntPtr)(&checkedListeners),
                    (IntPtr)(&blockedListeners),
                    (IntPtr)(&present)
                ),
                "Audio geometry occlusion read failed"
            );
            return present == 0
                ? null
                : new AudioGeometryOcclusionState(
                    AudioGeometryOcclusion.FromNative(options),
                    (AudioGeometryOcclusionStatus)status,
                    checkedListeners,
                    blockedListeners
                );
        }
    }

    public bool Equals(AudioVoice other) => Id == other.Id;

    public override bool Equals(object? obj) => obj is AudioVoice other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(AudioVoice left, AudioVoice right) => left.Equals(right);

    public static bool operator !=(AudioVoice left, AudioVoice right) => !left.Equals(right);

    internal static uint SecondsToMilliseconds(float seconds) =>
        AudioGuards.SecondsToMilliseconds(seconds, nameof(seconds));

    private void ThrowIfInvalid()
    {
        if (Id.IsEmpty)
            throw new InvalidOperationException("Audio voice handle is empty.");
        if (State == AudioPlaybackState.Invalid)
            throw new InvalidOperationException("Audio voice handle is not valid.");
    }
}
