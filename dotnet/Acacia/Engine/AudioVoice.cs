namespace Acacia.Engine;

/// <summary>Lightweight handle to one runtime audio voice.</summary>
public readonly struct AudioVoice : IEquatable<AudioVoice>
{
    internal AudioVoice(uint voiceId) => Id = AudioVoiceId.FromNative(voiceId);

    /// <summary>Runtime voice identifier.</summary>
    public AudioVoiceId Id { get; }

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
        StatusCode status = NativeMethods.acacia_audio_voice_set_volume(Id.NativeValue, volume, SecondsToMilliseconds(fade.Seconds), (byte)fade.Shape);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice volume change failed", status));
    }

    /// <summary>Per-voice pitch multiplier.</summary>
    public float Pitch
    {
        get
        {
            ThrowIfInvalid();
            float pitch = NativeMethods.acacia_audio_voice_get_pitch(Id.NativeValue);
            AudioGuards.RequirePositive(pitch, nameof(Pitch));
            return pitch;
        }
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            ThrowIfInvalid();
            StatusCode status = NativeMethods.acacia_audio_voice_set_pitch(Id.NativeValue, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice pitch change failed", status));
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

    public unsafe void SetCone(AudioCone? cone)
    {
        FfiAudioCone value = cone?.ToNative() ?? default;
        AudioInterop.Check(NativeMethods.acacia_audio_voice_set_cone(Id.NativeValue, cone.HasValue ? (IntPtr)(&value) : IntPtr.Zero), "Audio voice cone change failed");
    }

    public void SetOcclusion(AudioOcclusion occlusion)
    {
        occlusion.Validate();
        AudioInterop.Check(NativeMethods.acacia_audio_voice_set_occlusion(Id.NativeValue, occlusion.Occlusion, occlusion.Obstruction), "Audio voice occlusion change failed");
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
