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

public sealed class AudioEventInstance : IDisposable
{
    private bool _released;

    internal AudioEventInstance(uint id, string eventPath = "") { Id = id; EventPath = eventPath; }
    internal uint Id { get; }
    internal string EventPath { get; }
    internal bool LocallyReleased => _released;
    internal List<AudioCallback<AudioMarker>> MarkerCallbacks { get; } = new();

    public IDisposable OnMarker(Action<AudioMarker> callback)
    {
        ObjectDisposedException.ThrowIf(_released, this);
        return new AudioCallback<AudioMarker>(MarkerCallbacks, callback);
    }

    public bool IsReleased => _released || AudioInterop.ReadBool(NativeMethods.acacia_audio_event_is_released(Id), "Audio event ownership read failed");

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

    public float Pitch
    {
        get { ThrowIfReleased(); return RequireFinite(NativeMethods.acacia_audio_event_get_pitch(Id)); }
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            ThrowIfReleased();
            AudioInterop.Check(NativeMethods.acacia_audio_event_set_pitch(Id, value), "Audio event pitch change failed");
        }
    }

    public bool IsPaused
    {
        get { ThrowIfReleased(); return AudioInterop.ReadBool(NativeMethods.acacia_audio_event_get_paused(Id), "Audio event pause state read failed"); }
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

    public void Stop(AudioFade fade)
    {
        AudioGuards.RequireFade(fade, nameof(fade));
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_stop(Id, AudioVoice.SecondsToMilliseconds(fade.Seconds), (byte)fade.Shape), "Audio event stop failed");
    }

    public void KeyOff() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_key_off(Id), "Audio event key-off failed"); }
    public void Pause() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_pause(Id), "Audio event pause failed"); }
    public void Resume() { ThrowIfReleased(); AudioInterop.Check(NativeMethods.acacia_audio_event_resume(Id), "Audio event resume failed"); }

    /// <summary>Configure one of eight gain modulators for current and future voices. Event updates retry when the audio command queue is full.</summary>
    public unsafe void SetVolumeModulator(int slot, AudioVolumeModulator? modulator)
    {
        AudioVolumeModulator.ValidateSlot(slot);
        FfiAudioVolumeModulator value = modulator?.ToNative() ?? default;
        ThrowIfReleased();
        AudioInterop.Check(NativeMethods.acacia_audio_event_set_volume_modulator(Id, (uint)slot, (IntPtr)(&value)),
            "Event volume modulator change failed");
    }

    /// <summary>Read the desired configuration, or null for an empty slot.</summary>
    public unsafe AudioVolumeModulator? GetVolumeModulator(int slot)
    {
        AudioVolumeModulator.ValidateSlot(slot);
        ThrowIfReleased();
        FfiAudioVolumeModulator value;
        AudioInterop.Check(NativeMethods.acacia_audio_event_get_volume_modulator(Id, (uint)slot, (IntPtr)(&value)),
            "Event volume modulator read failed");
        return AudioVolumeModulator.FromNative(value);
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
        if (!IsReleased)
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
