namespace Acacia.Engine;

/// <summary>Lightweight handle to one runtime audio voice.</summary>
public readonly struct AudioVoice : IEquatable<AudioVoice>
{
    internal AudioVoice(uint voiceId) => Id = new AudioVoiceId(voiceId);

    /// <summary>Runtime voice identifier.</summary>
    public AudioVoiceId Id { get; }

    /// <summary>Whether this handle still points at a voice known to the audio runtime.</summary>
    public bool IsValid => State != AudioPlaybackState.Invalid;

    /// <summary>Whether this voice is currently audible or virtualized for possible future audibility.</summary>
    public bool IsPlaying => State is AudioPlaybackState.Playing or AudioPlaybackState.Virtualized;

    /// <summary>Current playback state.</summary>
    public AudioPlaybackState State => Id.IsEmpty
        ? AudioPlaybackState.Invalid
        : (AudioPlaybackState)NativeMethods.acacia_audio_voice_get_state(Id.Value);

    /// <summary>Stop this voice, optionally fading out over the given duration in seconds.</summary>
    public void Stop(float fadeSeconds = 0f)
    {
        if (Id.IsEmpty)
            return;

        uint fadeMs = SecondsToMilliseconds(fadeSeconds);
        StatusCode status = NativeMethods.acacia_audio_voice_stop(Id.Value, fadeMs);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice stop failed", status));
    }

    /// <summary>Pause this voice.</summary>
    public void Pause()
    {
        if (Id.IsEmpty)
            return;

        StatusCode status = NativeMethods.acacia_audio_voice_pause(Id.Value);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice pause failed", status));
    }

    /// <summary>Resume this voice after a pause.</summary>
    public void Resume()
    {
        if (Id.IsEmpty)
            return;

        StatusCode status = NativeMethods.acacia_audio_voice_resume(Id.Value);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio voice resume failed", status));
    }

    /// <summary>Per-voice linear volume override.</summary>
    public float Volume
    {
        get => Id.IsEmpty ? 0f : NativeMethods.acacia_audio_voice_get_volume(Id.Value);
        set
        {
            if (Id.IsEmpty)
                return;

            StatusCode status = NativeMethods.acacia_audio_voice_set_volume(Id.Value, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice volume change failed", status));
        }
    }

    /// <summary>Per-voice pitch multiplier.</summary>
    public float Pitch
    {
        get => Id.IsEmpty ? 1f : NativeMethods.acacia_audio_voice_get_pitch(Id.Value);
        set
        {
            if (Id.IsEmpty)
                return;

            StatusCode status = NativeMethods.acacia_audio_voice_set_pitch(Id.Value, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice pitch change failed", status));
        }
    }

    /// <summary>Per-voice stereo pan, from -1.0 left to 1.0 right.</summary>
    public float Pan
    {
        get => Id.IsEmpty ? 0f : NativeMethods.acacia_audio_voice_get_pan(Id.Value);
        set
        {
            if (Id.IsEmpty)
                return;

            StatusCode status = NativeMethods.acacia_audio_voice_set_pan(Id.Value, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio voice pan change failed", status));
        }
    }

    public bool Equals(AudioVoice other) => Id == other.Id;

    public override bool Equals(object? obj) => obj is AudioVoice other && Equals(other);

    public override int GetHashCode() => Id.GetHashCode();

    public static bool operator ==(AudioVoice left, AudioVoice right) => left.Equals(right);

    public static bool operator !=(AudioVoice left, AudioVoice right) => !left.Equals(right);

    internal static uint SecondsToMilliseconds(float seconds) =>
        seconds <= 0f ? 0u : (uint)MathF.Round(seconds * 1000f);
}
