namespace Acacia.Engine.Audio;

public sealed partial class AudioEventInstance : IDisposable
{
    private bool _released;

    internal AudioEventInstance(uint id, AssetId eventAsset = default, bool ownsInstance = true)
    {
        NativeId = id;
        EventAsset = eventAsset;
        OwnsInstance = ownsInstance;
    }

    internal bool OwnsInstance { get; }
    internal uint NativeId { get; }

    /// <summary>The instance a concurrency decision names.</summary>
    public AudioEventId Id => new(NativeId);

    /// <summary>The event asset this instance plays, or empty when the engine named it by a path.</summary>
    internal AssetId EventAsset { get; }
    internal bool LocallyReleased => _released;
    internal List<AudioCallback<AudioMarker>> MarkerCallbacks { get; } = new();
    internal List<AudioCallback<AudioEventStopped>> StoppedCallbacks { get; } = new();

    public IDisposable OnMarker(Action<AudioMarker> callback)
    {
        ObjectDisposedException.ThrowIf(_released, this);
        return new AudioCallback<AudioMarker>(MarkerCallbacks, callback);
    }

    /// <summary>
    /// Runs <paramref name="callback"/> each time this instance stops and plays no more, during the dispatch of the
    /// frame's engine events, as <see cref="OnMarker"/> does. When the engine also released the instance, the callback
    /// runs before the instance is invalidated, which ends every subscription on it.
    /// </summary>
    public IDisposable OnStopped(Action<AudioEventStopped> callback)
    {
        ObjectDisposedException.ThrowIf(_released, this);
        return new AudioCallback<AudioEventStopped>(StoppedCallbacks, callback);
    }

    /// <summary>
    /// A borrowed view of the nested child, available after its asset loads. Disposing the view does not release the
    /// child.
    /// </summary>
    public unsafe AudioEventInstance? Child
    {
        get
        {
            ThrowIfReleased();
            uint child;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_child(NativeId, (IntPtr)(&child)),
                "Nested child read failed"
            );
            return child == 0 ? null : AudioEventDispatcher.GetOrRegisterBorrowed(child);
        }
    }

    public unsafe AudioEventInstance? Parent
    {
        get
        {
            ThrowIfReleased();
            uint parent;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_parent(NativeId, (IntPtr)(&parent)),
                "Nested parent read failed"
            );
            return parent == 0 ? null : AudioEventDispatcher.GetOrRegisterBorrowed(parent);
        }
    }

    public string AssetReference
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadText(NativeId, NativeMethods.acacia_audio_event_get_asset_reference);
        }
    }

    /// <summary>Effective playback and bus-automation destination, inherited or authored.</summary>
    public AudioBus Bus
    {
        get
        {
            ThrowIfReleased();
            return AudioMixer.GetBus(AudioInterop.ReadText(NativeId, NativeMethods.acacia_audio_event_get_bus));
        }
    }

    /// <summary>
    /// For nested instruments, route children through this event's effective bus. Change before Start or after
    /// stopping; effects, sends and timeline remain the child's. The choice survives restarts.
    /// </summary>
    public bool InheritBus
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_event_get_inherit_bus(NativeId),
                "Bus inheritance read failed"
            );
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_inherit_bus(NativeId, value ? (byte)1 : (byte)0),
                "Bus inheritance change failed"
            );
        }
    }

    /// <summary>
    /// For nested instruments, follow matching local parent parameters on the next update. Explicit overrides and
    /// read-only child parameters are excluded. Numeric kinds must match and values clamp to child ranges; labels map
    /// by name. Disabling restores independently edited child values. Unloaded children are validated on load.
    /// </summary>
    public bool InheritParameters
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_event_get_inherit_parameters(NativeId),
                "Parameter inheritance read failed"
            );
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_inherit_parameters(NativeId, value ? (byte)1 : (byte)0),
                "Parameter inheritance change failed"
            );
        }
    }

    public unsafe AudioListenerSelection? Listeners
    {
        get
        {
            ThrowIfReleased();
            byte present = 0,
                mask = 0,
                blend = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_listeners(
                    NativeId,
                    (IntPtr)(&present),
                    (IntPtr)(&mask),
                    (IntPtr)(&blend)
                ),
                "Event listener read failed"
            );
            return present != 0 ? new AudioListenerSelection(mask, (AudioListenerBlend)blend) : null;
        }
        set
        {
            value?.Validate();
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_listeners(
                    NativeId,
                    value.HasValue ? (byte)1 : (byte)0,
                    value?.Mask ?? 0,
                    (byte)(value?.Blend ?? AudioListenerBlend.Nearest)
                ),
                "Event listener update failed"
            );
        }
    }

    public unsafe AudioListenerSelection EffectiveListeners
    {
        get
        {
            ThrowIfReleased();
            byte mask = 0,
                blend = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_effective_listeners(NativeId, (IntPtr)(&mask), (IntPtr)(&blend)),
                "Effective event listener read failed"
            );
            return new(mask, (AudioListenerBlend)blend);
        }
    }

    public bool IsReleased =>
        _released
        || AudioInterop.ReadBool(
            NativeMethods.acacia_audio_event_is_released(NativeId),
            "Audio event ownership read failed"
        );

    public bool IsRuntimeOwned
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_event_is_runtime_owned(NativeId),
                "Audio event ownership read failed"
            );
        }
    }

    public EventState State
    {
        get
        {
            ThrowIfReleased();
            var state = (EventState)NativeMethods.acacia_audio_event_get_state(NativeId);
            if (!EnumGuards.IsDefined(state))
                throw AudioException.Failure("Audio event state read failed");
            return state;
        }
    }

    public float Volume
    {
        get
        {
            ThrowIfReleased();
            return RequireFinite(NativeMethods.acacia_audio_event_get_volume(NativeId));
        }
        set
        {
            RequireVolume(value);
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_volume(NativeId, value),
                "Audio event volume change failed"
            );
        }
    }

    /// <summary>
    /// Desired local weight in 0..1 for a snapshot instrument. Same-name instances contribute their maximum current
    /// weight; zero keeps the instance owned. The target survives restarts.
    /// </summary>
    public float SnapshotIntensity
    {
        get
        {
            ThrowIfReleased();
            return RequireFinite(NativeMethods.acacia_audio_event_get_snapshot_intensity(NativeId));
        }
        set => SetSnapshotIntensity(value, AudioFade.Immediate);
    }

    /// <summary>
    /// Apply on the next event update, no earlier than the scheduled start. Before starting, this overrides the asset
    /// attack. Fades follow the DSP clock while paused; stopping instances reject edits.
    /// </summary>
    public void SetSnapshotIntensity(float intensity, AudioFade fade)
    {
        AudioGuards.RequireParameter(
            intensity is >= 0f and <= 1f,
            "event",
            "snapshot intensity must be finite and in 0..=1"
        );
        _ = AudioGuards.FadeMilliseconds(fade, nameof(fade));
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_set_snapshot_intensity(
                NativeId,
                intensity,
                fade.Seconds,
                (byte)fade.Shape
            ),
            "Snapshot intensity change failed"
        );
    }

    public float PlaybackRate
    {
        get
        {
            ThrowIfReleased();
            return RequireFinite(NativeMethods.acacia_audio_event_get_playback_rate(NativeId));
        }
        set
        {
            RequirePlaybackRate(value);
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_playback_rate(NativeId, value),
                "Audio event playback rate change failed"
            );
        }
    }

    /// <summary>
    /// Desired local processing controls. Parent tempo multiplies and transposition adds; authored parameter
    /// transposition curves add semitones during event updates without changing these base values. Leaf quality remains
    /// fixed while running. Updates retry on queue backpressure.
    /// </summary>
    public unsafe AudioTimeStretchOptions TimeStretch
    {
        get
        {
            ThrowIfReleased();
            float tempo = 0,
                transpose = 0;
            byte quality = 0;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_time_stretch(
                    NativeId,
                    (IntPtr)(&tempo),
                    (IntPtr)(&transpose),
                    (IntPtr)(&quality)
                ),
                "Time stretch read failed"
            );
            return new(tempo, transpose, (AudioTimeStretchQuality)quality);
        }
        set
        {
            value.Validate();
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_time_stretch(
                    NativeId,
                    value.Tempo,
                    value.TransposeSemitones,
                    (byte)value.Quality
                ),
                "Time stretch update failed"
            );
        }
    }

    public float Tempo
    {
        get => TimeStretch.Tempo;
        set
        {
            AudioGuards.RequireParameter(value is >= 0.25f and <= 4f, "tempo", "must be finite and in 0.25..=4.0");
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_tempo(NativeId, value), "Tempo update failed");
        }
    }

    public float TransposeSemitones
    {
        get => TimeStretch.TransposeSemitones;
        set
        {
            AudioGuards.RequireParameter(
                value is >= -24f and <= 24f,
                "transposition",
                "must be finite and in -24..=24 semitones"
            );
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_transpose_semitones(NativeId, value),
                "Transposition update failed"
            );
        }
    }

    public bool IsPaused
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(
                NativeMethods.acacia_audio_event_get_paused(NativeId),
                "Audio event pause state read failed"
            );
        }
    }

    /// <summary>
    /// The game object this instance belongs to, which groups that limit per owner count it for, or null. Change before
    /// Start or after stopping. Referenced events inherit it.
    /// </summary>
    public unsafe AudioOwnerId? ConcurrencyOwner
    {
        get
        {
            ThrowIfReleased();
            ulong owner;
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_get_concurrency_owner(NativeId, (IntPtr)(&owner)),
                "Concurrency owner read failed"
            );
            return AudioOwnerId.FromNative(owner);
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_concurrency_owner(NativeId, value?.Value ?? 0),
                "Concurrency owner change failed"
            );
        }
    }

    public double TimelinePosition
    {
        get
        {
            ThrowIfReleased();
            double position = NativeMethods.acacia_audio_event_get_timeline_position(NativeId);
            if (!double.IsFinite(position))
                throw AudioException.Failure("Audio event timeline read failed");
            return position;
        }
        set
        {
            AudioGuards.RequireParameter(
                double.IsFinite(value) && value >= 0.0,
                "event",
                "timeline position must be finite and non-negative"
            );
            ThrowIfReleased();
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_timeline_position(NativeId, value),
                "Audio event timeline change failed"
            );
        }
    }

    /// <summary>
    /// Latest accepted transition or live seek, until restart or another request. StartSample is planned until Started,
    /// then actual. Renderer progress may lead audible output.
    /// </summary>
    public unsafe AudioTransitionStatus? Transition
    {
        get
        {
            ThrowIfReleased();
            FfiAudioTransitionStatus status;
            int result = NativeMethods.acacia_audio_event_get_transition_status(NativeId, (IntPtr)(&status));
            if (result < 0)
                throw AudioException.Failure("Audio event transition status read failed");
            return result == 0
                ? null
                : new AudioTransitionStatus(
                    (AudioTransitionPhase)status.Phase,
                    (AudioTransitionLatePolicy)status.LatePolicy,
                    status.DestinationSeconds,
                    status.HasStartSample != 0 ? status.StartSample : null,
                    status.CancellationRequested != 0
                );
        }
    }

    public string? Error
    {
        get
        {
            ThrowIfReleased();
            string error = AudioInterop.ReadText(NativeId, NativeMethods.acacia_audio_event_get_error);
            return error.Length == 0 ? null : error;
        }
    }

    public void Start(Quantization quantization = default)
    {
        AudioClock.Validate(quantization);
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_start(NativeId, quantization.WireKind, quantization.WireMultiple),
            "Audio event start failed"
        );
    }

    /// <summary>
    /// Stops at once, with a few milliseconds of ramp so that it does not click, or fades out over
    /// <paramref name="fadeSeconds"/>.
    /// </summary>
    public void Stop(float fadeSeconds = 0f) => Stop(AudioFade.Linear(fadeSeconds));

    /// <summary>Trigger a matching transition. A null policy uses the event definition.</summary>
    public unsafe void TriggerTransition(AudioTransition transition, AudioTransitionLatePolicy? latePolicy = null)
    {
        if (latePolicy is { } policy && !EnumGuards.IsDefined(policy))
            throw new ArgumentOutOfRangeException(nameof(latePolicy));
        byte[] bytes = transition.Utf8();
        ThrowIfReleased();
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_trigger_transition(
                    NativeId,
                    (IntPtr)data,
                    bytes.Length,
                    latePolicy is { } value ? (byte)value : byte.MaxValue
                ),
                "Audio event transition failed"
            );
    }

    public void Stop(AudioFade fade)
    {
        AudioGuards.RequireParameter(float.IsFinite(fade.Seconds) && fade.Seconds >= 0f, "event", "invalid stop fade");
        AudioGuards.RequireFade(fade, nameof(fade));
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_stop(
                NativeId,
                AudioVoice.SecondsToMilliseconds(fade.Seconds),
                (byte)fade.Shape
            ),
            "Audio event stop failed"
        );
    }

    /// <summary>
    /// Request cancellation before the outgoing fade commits, preserving the original source. True queues an attempt
    /// for the next event update; the renderer may still commit first. Inspect Transition for the outcome.
    /// </summary>
    public bool CancelTransition()
    {
        ThrowIfReleased();
        int result = NativeMethods.acacia_audio_event_cancel_transition(NativeId);
        if (result < 0)
            throw AudioException.Failure("Audio event transition cancellation failed");
        return result != 0;
    }

    public void KeyOff()
    {
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_key_off(NativeId), "Audio event key-off failed");
    }

    public void Pause()
    {
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_pause(NativeId), "Audio event pause failed");
    }

    public void Resume()
    {
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_resume(NativeId), "Audio event resume failed");
    }

    /// <summary>Read the desired installation handle, or null for an empty slot.</summary>
    public unsafe AudioModulation? GetModulator(int slot)
    {
        AudioModulator.ValidateSlot(slot);
        ThrowIfReleased();
        FfiAudioModulatorHandle value;
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_get_modulator(NativeId, (uint)slot, (IntPtr)(&value)),
            "Event modulator read failed"
        );
        return AudioModulation.FromNative(value);
    }

    /// <summary>
    /// Asks the music this instance plays for the stinger of a named trigger. Throws when the instance is not playing
    /// or no stinger table in it has the trigger.
    /// </summary>
    public unsafe void PostMusicTrigger(string trigger)
    {
        ThrowIfReleased();
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(trigger, nameof(trigger));
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_music_post_trigger(NativeId, (IntPtr)data, bytes.Length),
                "Audio music trigger failed"
            );
    }

    /// <summary>
    /// Reads what a named trigger has done on this instance since it started. A trigger never posted reads as the
    /// default status.
    /// </summary>
    public unsafe AudioMusicTriggerStatus GetMusicTriggerStatus(string trigger)
    {
        ThrowIfReleased();
        uint id = NativeId;
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(trigger, nameof(trigger));
        FfiAudioMusicTriggerStatus value;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_music_get_trigger_status(id, (IntPtr)data, bytes.Length, (IntPtr)(&value)),
                "Audio music trigger status read failed"
            );
        string? error = !AudioInterop.ReadBool(value.HasError, "Invalid music trigger error state")
            ? null
            : AudioInterop.ReadText(0, (_, buffer, capacity) =>
            {
                fixed (byte* data = bytes)
                    return NativeMethods.acacia_audio_music_get_trigger_error(
                        id,
                        (IntPtr)data,
                        bytes.Length,
                        buffer,
                        capacity
                    );
            });
        return new(
            AudioInterop.ReadBool(value.Pending, "Invalid music trigger pending state"),
            AudioInterop.ReadBool(value.HasLastStart, "Invalid music trigger start state")
                ? value.LastStartSample
                : null,
            error
        );
    }

    public float GetSendLevel(AudioBus bus, AudioSendTap tap = AudioSendTap.PostFader)
    {
        ThrowIfReleased();
        return RequireFinite(
            NativeMethods.acacia_audio_event_get_send(
                NativeId,
                bus.Id.Value,
                tap == AudioSendTap.PreFader ? (byte)1 : (byte)0
            )
        );
    }

    public unsafe void SetParameter(AudioParameter parameter, float value)
    {
        byte[] bytes = parameter.Utf8();
        AudioGuards.RequireParameter(float.IsFinite(value), "event", "parameter must be finite");
        ThrowIfReleased();
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_parameter(NativeId, (IntPtr)data, bytes.Length, value),
                "Audio event parameter change failed"
            );
    }

    public unsafe float GetParameter(AudioParameter parameter)
    {
        byte[] bytes = parameter.Utf8();
        ThrowIfReleased();
        fixed (byte* data = bytes)
            return RequireFinite(NativeMethods.acacia_audio_event_get_parameter(NativeId, (IntPtr)data, bytes.Length));
    }

    public unsafe void SetParameterLabel(AudioParameter parameter, string label)
    {
        byte[] names = parameter.Utf8();
        ArgumentNullException.ThrowIfNull(label);
        AudioGuards.RequireParameter(label.Length != 0, "event", "unknown parameter label");
        byte[] labels = RuntimeReferenceGuards.GetUtf8Bytes(label, nameof(label));
        ThrowIfReleased();
        fixed (byte* nameData = names)
        fixed (byte* labelData = labels)
            AudioInterop.Check(
                NativeMethods.acacia_audio_event_set_parameter_label(
                    NativeId,
                    (IntPtr)nameData,
                    names.Length,
                    (IntPtr)labelData,
                    labels.Length
                ),
                "Audio event label change failed"
            );
    }

    public unsafe void SetPlacement(AudioPlacement placement)
    {
        RequirePlacement(placement, nameof(placement));
        ThrowIfReleased();
        FfiAudioPlacement ffi = placement.ToFfi();
        TransformFrameCache.CommitPendingWrites();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_set_placement(NativeId, (IntPtr)(&ffi)),
            "Audio event placement change failed"
        );
    }

    public void SetProgrammerClip(AudioClipAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        RuntimeReferenceGuards.RequireAssetId(clip.Id, nameof(clip));
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_set_programmer_clip(NativeId, clip.Handle),
            "Audio programmer clip assignment failed"
        );
    }

    public void Dispose()
    {
        if (_released)
            return;
        if (OwnsInstance && !IsReleased)
            AudioInterop.Check(NativeMethods.acacia_audio_event_release(NativeId), "Audio event release failed");
        Invalidate();
        AudioEventDispatcher.Unregister(this);
    }

    internal void Invalidate()
    {
        _released = true;
        foreach (var callback in MarkerCallbacks.ToArray())
            callback.Dispose();
        foreach (var callback in StoppedCallbacks.ToArray())
            callback.Dispose();
    }

    internal static float RequireFinite(float value)
    {
        if (!float.IsFinite(value))
            throw AudioException.Failure("Audio parameter read failed");
        return value;
    }

    internal static void RequireVolume(float value) =>
        AudioGuards.RequireParameter(
            float.IsFinite(value) && value >= 0f,
            "event",
            "volume must be finite and non-negative"
        );

    internal static void RequirePlaybackRate(float value) =>
        AudioGuards.RequireParameter(
            float.IsFinite(value) && value > 0f,
            "event",
            "playback_rate must be finite and positive"
        );

    internal static void RequirePlacement(AudioPlacement placement, string name)
    {
        AudioGuards.RequireParameter(AudioGuards.IsFinitePosition(placement), "event", "event position must be finite");
        AudioGuards.RequirePlacement(placement, name);
    }

    private void ThrowIfReleased() => ObjectDisposedException.ThrowIf(IsReleased, this);

    public int EffectCount
    {
        get
        {
            ThrowIfReleased();
            int count = NativeMethods.acacia_audio_event_get_effect_count(NativeId);
            if (count < 0)
                throw AudioException.Failure("Event effect count read failed");
            return count;
        }
    }

    public AudioEffectKind GetEffectKind(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        int kind = NativeMethods.acacia_audio_event_get_effect_kind(NativeId, (uint)slot);
        if (kind < 0 || kind > byte.MaxValue || !EnumGuards.IsDefined((AudioEffectKind)kind))
            throw AudioException.Failure("Event effect type read failed");
        return (AudioEffectKind)kind;
    }

    /// <summary>
    /// Every parameter of the effect in <paramref name="slot"/>, in the order of its parameter enum. A custom effect
    /// lists the ones its processor declares.
    /// </summary>
    public AudioEffectParameterId[] GetEffectParameters(int slot)
    {
        AudioEffectKind kind = GetEffectKind(slot);
        int count = NativeMethods.acacia_audio_event_get_effect_param_count(NativeId, (uint)slot);
        if (count < 0)
            throw AudioException.Failure("Event effect parameter count read failed");
        return AudioEffectParameterId.All(kind, count);
    }

    /// <summary>
    /// The parameter called <paramref name="name"/> of the effect in <paramref name="slot"/>, or null when it has no
    /// such one.
    /// </summary>
    public AudioEffectParameterId? FindEffectParameter(int slot, string name)
    {
        ArgumentException.ThrowIfNullOrEmpty(name);
        foreach (AudioEffectParameterId parameter in GetEffectParameters(slot))
        {
            if (ReadEffectParameterName(slot, parameter) == name)
                return parameter;
        }
        return null;
    }

    private string ReadEffectParameterName(int slot, AudioEffectParameterId parameter) =>
        AudioInterop.ReadText(NativeId, (id, buffer, capacity) =>
            NativeMethods.acacia_audio_event_get_effect_param_name(
                id,
                (uint)slot,
                parameter.RequireCode(),
                buffer,
                capacity
            )
        );

    public AudioEffectParameterInfo GetEffectParameterInfo(int slot, AudioEffectParameterId parameter)
    {
        var info = ReadEffectParameterInfo(slot, parameter);
        string name = ReadEffectParameterName(slot, parameter);
        return AudioEffectParameterInfo.FromNative(
            name,
            in info,
            info.Shape == 3 ? ReadEffectData(slot, parameter, true) : default
        );
    }

    public unsafe AudioEffectParameterValue GetEffectParameter(int slot, AudioEffectParameterId parameter)
    {
        var info = ReadEffectParameterInfo(slot, parameter);
        switch (info.Shape)
        {
            case 0:
                return new AudioEffectParameterValue.Float(
                    RequireFinite(
                        NativeMethods.acacia_audio_event_get_effect_param(NativeId, (uint)slot, parameter.RequireCode())
                    )
                );
            case 1:
                int integer;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_event_get_effect_param_int(
                        NativeId,
                        (uint)slot,
                        parameter.RequireCode(),
                        (IntPtr)(&integer)
                    ),
                    "Event integer parameter read failed"
                );
                return new AudioEffectParameterValue.Integer(integer);
            case 2:
                byte boolean;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_event_get_effect_param_bool(
                        NativeId,
                        (uint)slot,
                        parameter.RequireCode(),
                        (IntPtr)(&boolean)
                    ),
                    "Event boolean parameter read failed"
                );
                return new AudioEffectParameterValue.Boolean(boolean != 0);
            case 3:
                return new AudioEffectParameterValue.Data(ReadEffectData(slot, parameter, false));
            default:
                throw new InvalidOperationException("Unknown event effect parameter type.");
        }
    }

    public unsafe void SetEffectParameter(int slot, AudioEffectParameterId parameter, AudioEffectParameterValue value)
    {
        ValidateEffectSlot(slot);
        ArgumentNullException.ThrowIfNull(value);
        AudioGuards.RequireParameter(
            value switch
            {
                AudioEffectParameterValue.Float number => float.IsFinite(number.Value),
                AudioEffectParameterValue.Data payload => payload.Value.Length <= 65_536,
                _ => true,
            },
            "effect parameter",
            "parameter type mismatch, non-finite value, or oversized data"
        );
        ThrowIfReleased();
        StatusCode status;
        switch (value)
        {
            case AudioEffectParameterValue.Float floating:
                status = NativeMethods.acacia_audio_event_set_effect_param(
                    NativeId,
                    (uint)slot,
                    parameter.RequireCode(),
                    floating.Value
                );
                break;
            case AudioEffectParameterValue.Integer integer:
                status = NativeMethods.acacia_audio_event_set_effect_param_int(
                    NativeId,
                    (uint)slot,
                    parameter.RequireCode(),
                    integer.Value
                );
                break;
            case AudioEffectParameterValue.Boolean boolean:
                status = NativeMethods.acacia_audio_event_set_effect_param_bool(
                    NativeId,
                    (uint)slot,
                    parameter.RequireCode(),
                    boolean.Value ? (byte)1 : (byte)0
                );
                break;
            case AudioEffectParameterValue.Data data:
                fixed (byte* bytes = data.Value.Span)
                    status = NativeMethods.acacia_audio_event_set_effect_param_data(
                        NativeId,
                        (uint)slot,
                        parameter.RequireCode(),
                        (IntPtr)bytes,
                        data.Value.Length
                    );
                break;
            default:
                throw new ArgumentException("Unknown audio effect parameter value type.", nameof(value));
        }
        AudioInterop.Check(status, "Event effect parameter change failed");
    }

    private unsafe FfiAudioEffectParameterInfo ReadEffectParameterInfo(int slot, AudioEffectParameterId parameter)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        FfiAudioEffectParameterInfo info;
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_get_effect_param_info(
                NativeId,
                (uint)slot,
                parameter.RequireCode(),
                (IntPtr)(&info)
            ),
            "Event effect parameter description read failed"
        );
        return info;
    }

    private unsafe byte[] ReadEffectData(int slot, AudioEffectParameterId parameter, bool defaultValue)
    {
        byte readDefault = defaultValue ? (byte)1 : (byte)0;
        int length = NativeMethods.acacia_audio_event_get_effect_param_data(
            NativeId,
            (uint)slot,
            parameter.RequireCode(),
            readDefault,
            IntPtr.Zero,
            0
        );
        if (length < 0)
            throw AudioException.Failure("Event data parameter read failed");
        byte[] data = new byte[length];
        fixed (byte* bytes = data)
        {
            if (
                NativeMethods.acacia_audio_event_get_effect_param_data(
                    NativeId,
                    (uint)slot,
                    parameter.RequireCode(),
                    readDefault,
                    (IntPtr)bytes,
                    length
                ) != length
            )
                throw new InvalidOperationException("Event data parameter changed during the read.");
        }
        return data;
    }

    public bool GetEffectBypass(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        return AudioInterop.ReadBool(
            NativeMethods.acacia_audio_event_get_effect_bypass(NativeId, (uint)slot),
            "Event effect bypass read failed"
        );
    }

    public void SetEffectBypass(int slot, bool bypass)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        AudioInterop.Check(
            NativeMethods.acacia_audio_event_set_effect_bypass(NativeId, (uint)slot, bypass ? (byte)1 : (byte)0),
            "Event effect bypass change failed"
        );
    }

    private static void ValidateEffectSlot(int slot) => RequireEffect(slot is >= 0 and < 8);

    private static void RequireEffect(bool valid) =>
        AudioGuards.RequireParameter(valid, "event effect", "unknown effect slot or parameter, or invalid typed value");
}
