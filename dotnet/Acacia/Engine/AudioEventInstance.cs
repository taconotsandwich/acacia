using System.Numerics;

namespace Acacia.Engine;

public enum EventState : byte
{
    Created = 0,
    Playing = 1,
    Sustaining = 2,
    Stopping = 3,
    Stopped = 4,
}

public enum AudioTransitionLatePolicy : byte
{
    /// <summary>Keep the old source playing until destination streams are primed.</summary>
    WaitForReady = 0,
    /// <summary>Keep the outgoing fade deadline; late destination data can leave a silent gap.</summary>
    KeepDeadline = 1,
}

public enum AudioTransitionPhase : byte
{
    Preparing = 0,
    WaitingForData = 1,
    Scheduled = 2,
    Fading = 3,
    Started = 4,
    Cancelled = 5,
    Rejected = 6,
}

public readonly record struct AudioTransitionStatus(
    AudioTransitionPhase Phase, AudioTransitionLatePolicy LatePolicy,
    double DestinationSeconds, ulong? StartSample, bool CancellationRequested);

public sealed class AudioEventInstance : IDisposable
{
    private bool _released;

    internal AudioEventInstance(uint id, string eventPath = "", bool ownsInstance = true)
    {
        Id = id;
        EventPath = eventPath;
        OwnsInstance = ownsInstance;
    }
    internal bool OwnsInstance { get; }
    internal uint Id { get; }
    internal string EventPath { get; }
    internal bool LocallyReleased => _released;
    internal List<AudioCallback<AudioMarker>> MarkerCallbacks { get; } = new();

    public IDisposable OnMarker(Action<AudioMarker> callback)
    {
        ObjectDisposedException.ThrowIf(_released, this);
        return new AudioCallback<AudioMarker>(MarkerCallbacks, callback);
    }

    /// <summary>A borrowed view of the nested child, available after its asset loads. Disposing the view does not release the child.</summary>
    public unsafe AudioEventInstance? Child
    {
        get
        {
            ThrowIfReleased();
            uint child;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_child(Id, (IntPtr)(&child)), "Nested child read failed");
            return child == 0 ? null : AudioEventDispatcher.GetOrRegisterBorrowed(child);
        }
    }

    public unsafe AudioEventInstance? Parent
    {
        get
        {
            ThrowIfReleased();
            uint parent;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_parent(Id, (IntPtr)(&parent)), "Nested parent read failed");
            return parent == 0 ? null : AudioEventDispatcher.GetOrRegisterBorrowed(parent);
        }
    }

    public string AssetReference
    {
        get { ThrowIfReleased(); return AudioInterop.ReadText(Id, NativeMethods.acacia_audio_event_get_asset_reference); }
    }

    /// <summary>Effective playback and bus-automation destination, inherited or authored.</summary>
    public string BusName
    {
        get { ThrowIfReleased(); return AudioInterop.ReadText(Id, NativeMethods.acacia_audio_event_get_bus); }
    }

    /// <summary>For nested instruments, route children through this event's effective bus. Change before Start or after stopping; effects, sends and timeline remain the child's. The choice survives restarts.</summary>
    public bool InheritBus
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_get_inherit_bus(Id), "Bus inheritance read failed");
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_inherit_bus(Id, value ? (byte)1 : (byte)0), "Bus inheritance change failed");
        }
    }

    /// <summary>For nested instruments, follow matching local parent parameters on the next update. Explicit overrides and read-only child parameters are excluded. Numeric kinds must match and values clamp to child ranges; labels map by name. Disabling restores independently edited child values. Unloaded children are validated on load.</summary>
    public bool InheritParameters
    {
        get
        {
            ThrowIfReleased();
            return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_get_inherit_parameters(Id), "Parameter inheritance read failed");
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_inherit_parameters(Id, value ? (byte)1 : (byte)0), "Parameter inheritance change failed");
        }
    }

    public unsafe AudioListenerSelection? Listeners
    {
        get
        {
            ThrowIfReleased();
            byte present = 0, mask = 0, blend = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_listeners(Id, (IntPtr)(&present), (IntPtr)(&mask), (IntPtr)(&blend)), "Event listener read failed");
            return present != 0 ? new AudioListenerSelection(mask, (AudioListenerBlend)blend) : null;
        }
        set
        {
            value?.Validate();
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_listeners(Id, value.HasValue ? (byte)1 : (byte)0, value?.Mask ?? 0, (byte)(value?.Blend ?? AudioListenerBlend.Nearest)), "Event listener update failed");
        }
    }

    public unsafe AudioListenerSelection EffectiveListeners
    {
        get
        {
            ThrowIfReleased();
            byte mask = 0, blend = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_effective_listeners(Id, (IntPtr)(&mask), (IntPtr)(&blend)), "Effective event listener read failed");
            return new(mask, (AudioListenerBlend)blend);
        }
    }

    public bool IsReleased => _released || AudioInterop.ReadBool(NativeMethods.acacia_audio_event_is_released(Id), "Audio event ownership read failed");

    public bool IsRuntimeOwned
    {
        get { ThrowIfReleased(); return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_is_runtime_owned(Id), "Audio event ownership read failed"); }
    }

    public EventState State
    {
        get
        {
            ThrowIfReleased();
            var state = (EventState)NativeMethods.acacia_audio_event_get_state(Id);
            if (!Enum.IsDefined(state))
                throw new InvalidOperationException(NativeErrors.Describe("Audio event state read failed"));
            return state;
        }
    }

    public float Volume
    {
        get { ThrowIfReleased(); return RequireFinite(NativeMethods.acacia_audio_event_get_volume(Id)); }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_volume(Id, value), "Audio event volume change failed");
        }
    }

    /// <summary>Desired local weight in 0..1 for a snapshot instrument. Same-name instances contribute their maximum current weight; zero keeps the instance owned. The target survives restarts.</summary>
    public float SnapshotIntensity
    {
        get { ThrowIfReleased(); return RequireFinite(NativeMethods.acacia_audio_event_get_snapshot_intensity(Id)); }
        set => SetSnapshotIntensity(value, AudioFade.Immediate);
    }

    /// <summary>Apply on the next event update, no earlier than the scheduled start. Before starting, this overrides the asset attack. Fades follow the DSP clock while paused; stopping instances reject edits.</summary>
    public void SetSnapshotIntensity(float intensity, AudioFade fade)
    {
        if (!float.IsFinite(intensity) || intensity < 0 || intensity > 1)
            throw new ArgumentOutOfRangeException(nameof(intensity));
        AudioGuards.RequireFade(fade, nameof(fade));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_snapshot_intensity(Id, intensity, fade.Seconds, (byte)fade.Shape), "Snapshot intensity change failed");
    }

    public float PlaybackRate
    {
        get { ThrowIfReleased(); return RequireFinite(NativeMethods.acacia_audio_event_get_playback_rate(Id)); }
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_playback_rate(Id, value), "Audio event playback rate change failed");
        }
    }

    /// <summary>Desired local processing controls. Parent tempo multiplies and transposition adds; authored parameter transposition curves add semitones during event updates without changing these base values. Leaf quality remains fixed while running. Updates retry on queue backpressure.</summary>
    public unsafe AudioTimeStretchOptions TimeStretch
    {
        get
        {
            ThrowIfReleased();
            float tempo = 0, transpose = 0;
            byte quality = 0;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_time_stretch(Id, (IntPtr)(&tempo), (IntPtr)(&transpose), (IntPtr)(&quality)), "Time stretch read failed");
            return new(tempo, transpose, (AudioTimeStretchQuality)quality);
        }
        set
        {
            value.Validate();
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_time_stretch(Id, value.Tempo, value.TransposeSemitones, (byte)value.Quality), "Time stretch update failed");
        }
    }

    public float Tempo
    {
        get => TimeStretch.Tempo;
        set
        {
            if (!float.IsFinite(value) || value < 0.25f || value > 4) throw new ArgumentOutOfRangeException(nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_tempo(Id, value), "Tempo update failed");
        }
    }

    public float TransposeSemitones
    {
        get => TimeStretch.TransposeSemitones;
        set
        {
            if (!float.IsFinite(value) || value < -24 || value > 24) throw new ArgumentOutOfRangeException(nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_transpose_semitones(Id, value), "Transposition update failed");
        }
    }

    public bool IsPaused
    {
        get { ThrowIfReleased(); return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_get_paused(Id), "Audio event pause state read failed"); }
    }

    /// <summary>Owner identity for owner-scoped concurrency. Change before Start or after stopping. Referenced events inherit it.</summary>
    public unsafe ulong ConcurrencyOwner
    {
        get
        {
            ThrowIfReleased();
            ulong owner;
            AudioInterop.Check(NativeMethods.acacia_audio_event_get_concurrency_owner(Id, (IntPtr)(&owner)), "Concurrency owner read failed");
            return owner;
        }
        set
        {
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_concurrency_owner(Id, value), "Concurrency owner change failed");
        }
    }

    public double TimelinePosition
    {
        get
        {
            ThrowIfReleased();
            double position = NativeMethods.acacia_audio_event_get_timeline_position(Id);
            if (!double.IsFinite(position))
                throw new InvalidOperationException(NativeErrors.Describe("Audio event timeline read failed"));
            return position;
        }
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_timeline_position(Id, value), "Audio event timeline change failed");
        }
    }

    /// <summary>Latest accepted transition or live seek, until restart or another request. StartSample is planned until Started, then actual. Renderer progress may lead audible output.</summary>
    public unsafe AudioTransitionStatus? Transition
    {
        get
        {
            ThrowIfReleased();
            FfiAudioTransitionStatus status;
            int result = NativeMethods.acacia_audio_event_get_transition_status(Id, (IntPtr)(&status));
            if (result < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio event transition status read failed"));
            return result == 0 ? null : new AudioTransitionStatus(
                (AudioTransitionPhase)status.Phase, (AudioTransitionLatePolicy)status.LatePolicy,
                status.DestinationSeconds, status.HasStartSample != 0 ? status.StartSample : null,
                status.CancellationRequested != 0);
        }
    }

    public string? Error
    {
        get
        {
            ThrowIfReleased();
            string error = AudioInterop.ReadText(Id, NativeMethods.acacia_audio_event_get_error);
            return error.Length == 0 ? null : error;
        }
    }

    public void Start(Quantization quantization = Quantization.None, byte beatMultiple = 1)
    {
        AudioClock.Validate(quantization, beatMultiple);
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_start(Id, (byte)quantization, beatMultiple), "Audio event start failed");
    }

    public void Stop(float fadeSeconds = 0.1f) => Stop(AudioFade.Linear(fadeSeconds));

    /// <summary>Trigger a matching named transition. A null policy uses the event definition.</summary>
    public unsafe void TriggerTransition(string name, AudioTransitionLatePolicy? latePolicy = null)
    {
        if (latePolicy is { } policy && !Enum.IsDefined(policy))
            throw new ArgumentOutOfRangeException(nameof(latePolicy));
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        ThrowIfReleased();
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_event_trigger_transition(Id, (IntPtr)data, bytes.Length,
                latePolicy is { } value ? (byte)value : byte.MaxValue), "Audio event transition failed");
    }

    public void Stop(AudioFade fade)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_stop(Id, AudioVoice.SecondsToMilliseconds(fade.Seconds), (byte)fade.Shape), "Audio event stop failed");
    }

    /// <summary>Request cancellation before the outgoing fade commits, preserving the original source. True queues an attempt for the next event update; the renderer may still commit first. Inspect Transition for the outcome.</summary>
    public bool CancelTransition()
    {
        ThrowIfReleased();
        int result = NativeMethods.acacia_audio_event_cancel_transition(Id);
        if (result < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio event transition cancellation failed"));
        return result != 0;
    }

    public void KeyOff() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_key_off(Id), "Audio event key-off failed"); }
    public void Pause() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_pause(Id), "Audio event pause failed"); }
    public void Resume() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_resume(Id), "Audio event resume failed"); }

    /// <summary>Configure one of eight modulators for current and future voices. Event updates retry when the audio command queue is full.</summary>
    public unsafe AudioModulation? SetModulator(int slot, AudioModulator? modulator)
    {
        AudioModulator.ValidateSlot(slot);
        FfiAudioModulator value = modulator?.ToNative() ?? default;
        ThrowIfReleased();
        FfiAudioModulatorHandle handle;
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_modulator(Id, (uint)slot, (IntPtr)(&value), (IntPtr)(&handle)),
            "Event modulator change failed");
        return AudioModulation.FromNative(handle);
    }

    /// <summary>Read the desired installation handle, or null for an empty slot.</summary>
    public unsafe AudioModulation? GetModulator(int slot)
    {
        AudioModulator.ValidateSlot(slot);
        ThrowIfReleased();
        FfiAudioModulatorHandle value;
        AudioInterop.Check(NativeMethods.acacia_audio_event_get_modulator(Id, (uint)slot, (IntPtr)(&value)),
            "Event modulator read failed");
        return AudioModulation.FromNative(value);
    }

    /// <summary>Set a route on current and future voices. Zero removes it; updates retry when the command queue is full.</summary>
    public void SetSend(AudioBusId bus, float level, bool preFader = false)
    {
        RuntimeReferenceGuards.RequireFinite(level, nameof(level));
        if (level < 0) throw new ArgumentOutOfRangeException(nameof(level));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_send(Id, bus.Value, level, preFader ? (byte)1 : (byte)0), "Event send change failed");
    }

    public float GetSendLevel(AudioBusId bus, bool preFader = false)
    {
        ThrowIfReleased();
        return RequireFinite(NativeMethods.acacia_audio_event_get_send(Id, bus.Value, preFader ? (byte)1 : (byte)0));
    }

    public void RemoveSend(AudioBusId bus, bool preFader = false)
    {
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_remove_send(Id, bus.Value, preFader ? (byte)1 : (byte)0), "Event send removal failed");
    }

    public int EffectCount
    {
        get
        {
            ThrowIfReleased();
            int count = NativeMethods.acacia_audio_event_get_effect_count(Id);
            if (count < 0) throw new InvalidOperationException(NativeErrors.Describe("Event effect count read failed"));
            return count;
        }
    }

    public AudioEffectType GetEffectType(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        int kind = NativeMethods.acacia_audio_event_get_effect_type(Id, (uint)slot);
        if (kind < 0 || kind > byte.MaxValue || !Enum.IsDefined((AudioEffectType)kind))
            throw new InvalidOperationException(NativeErrors.Describe("Event effect type read failed"));
        return (AudioEffectType)kind;
    }

    /// <summary>Read the desired base parameter before modulation.</summary>
    public float GetEffectParameter(int slot, int index)
    {
        ValidateEffectSlot(slot);
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        ThrowIfReleased();
        return RequireFinite(NativeMethods.acacia_audio_event_get_effect_param(Id, (uint)slot, (uint)index));
    }

    /// <summary>Change a base parameter on current and future voices. Edits survive stop/start and retry on event updates when the queue is full.</summary>
    public void SetEffectParameter(int slot, int index, float value)
    {
        ValidateEffectSlot(slot);
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_effect_param(Id, (uint)slot, (uint)index, value), "Event effect parameter change failed");
    }

    public bool GetEffectBypass(int slot)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_get_effect_bypass(Id, (uint)slot), "Event effect bypass read failed");
    }

    public void SetEffectBypass(int slot, bool bypass)
    {
        ValidateEffectSlot(slot);
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_effect_bypass(Id, (uint)slot, bypass ? (byte)1 : (byte)0), "Event effect bypass change failed");
    }

    private static void ValidateEffectSlot(int slot)
    {
        if (slot is < 0 or >= 8) throw new ArgumentOutOfRangeException(nameof(slot));
    }

    public unsafe void SetParameter(string name, float value)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        ThrowIfReleased();
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_parameter(Id, (IntPtr)data, bytes.Length, value), "Audio event parameter change failed");
    }

    public unsafe float GetParameter(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        ThrowIfReleased();
        fixed (byte* data = bytes)
            return RequireFinite(NativeMethods.acacia_audio_event_get_parameter(Id, (IntPtr)data, bytes.Length));
    }

    public unsafe void SetParameterLabel(string name, string label)
    {
        byte[] names = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        byte[] labels = RuntimeReferenceGuards.GetUtf8Bytes(label, nameof(label));
        ThrowIfReleased();
        fixed (byte* nameData = names)
        fixed (byte* labelData = labels)
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_parameter_label(Id, (IntPtr)nameData, names.Length, (IntPtr)labelData, labels.Length), "Audio event label change failed");
    }

    public void SetPosition3D(Vector3 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_position3d(Id, new Vec3 { X = position.X, Y = position.Y, Z = position.Z }), "Audio event position change failed");
    }

    public void SetPosition2D(Vector2 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_position2d(Id, new Vec2 { X = position.X, Y = position.Y }), "Audio event position change failed");
    }

    public void Attach(EntityRef target) => Attach(target, 0);

    internal void Attach(EntityRef target, byte dimension)
    {
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_attach(Id, target.Inner, dimension), "Audio event attachment failed");
    }

    public void SetProgrammerClip(AudioAsset clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        RuntimeReferenceGuards.RequireAssetId(clip.Id, nameof(clip));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_programmer_clip(Id, clip.Handle), "Audio programmer clip assignment failed");
    }

    public void Dispose()
    {
        if (_released)
            return;
        if (OwnsInstance && !IsReleased)
            AudioInterop.Check(NativeMethods.acacia_audio_event_release(Id), "Audio event release failed");
        Invalidate();
        AudioEventDispatcher.Unregister(this);
    }

    internal void Invalidate()
    {
        _released = true;
        foreach (var callback in MarkerCallbacks.ToArray()) callback.Dispose();
    }

    internal static float RequireFinite(float value)
    {
        if (!float.IsFinite(value))
            throw new InvalidOperationException(NativeErrors.Describe("Audio parameter read failed"));
        return value;
    }

    private void ThrowIfReleased() => ObjectDisposedException.ThrowIf(IsReleased, this);
}
