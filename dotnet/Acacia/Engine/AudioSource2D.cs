namespace Acacia.Engine;

/// <summary>Controllable audio source component attached to a node.</summary>
public sealed class AudioSource2D : Component2D
{
    internal AudioSource2D(EntityRef entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity.Inner);
    }

    /// <summary>Whether this component has a default sound assigned.</summary>
    public bool HasSound => AudioGuards.ReadBoolByte(
        NativeMethods.acacia_audio_source2d_has_sound(Entity.Inner),
        nameof(HasSound));

    /// <summary>Default bus route for sounds played by this component.</summary>
    public AudioBusId Bus
    {
        get => new(ReadData().BusId);
        set
        {
            FfiAudioSource data = ReadData();
            data.BusId = value.Value;
            WriteData(in data);
        }
    }

    /// <summary>Play this component's assigned sound and return a controllable voice.</summary>
    public AudioVoice Play(in AudioPlayOptions options = default)
    {
        AudioGuards.RequirePlayOptions(options, nameof(options));
        var merged = ApplyDefaults(options);
        unsafe
        {
            FfiAudioPlayOptions ffiOptions = FfiAudioPlayOptions.From(merged);
            uint voiceId;
            StatusCode status = NativeMethods.acacia_audio_source2d_play(
                Entity.Inner,
                0,
                (nint)(&ffiOptions),
                (nint)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D play failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>Assign the default sound used by <see cref="Play"/>.</summary>
    public void SetSound(AudioAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");

        StatusCode status = NativeMethods.acacia_audio_source2d_set_sound(Entity.Inner, sound.Handle);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D sound assignment failed", status));
    }

    /// <summary>Clear the default sound used by <see cref="Play"/>.</summary>
    public void ClearSound()
    {
        StatusCode status = NativeMethods.acacia_audio_source2d_clear_sound(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D sound clear failed", status));
    }

    /// <summary>Stop every voice currently tracked by this component.</summary>
    public void StopAll(float fadeSeconds = 0f)
    {
        StatusCode status = NativeMethods.acacia_audio_source2d_stop_all(
            Entity.Inner,
            AudioVoice.SecondsToMilliseconds(fadeSeconds));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D stop failed", status));
    }

    /// <summary>Pause every voice currently tracked by this component.</summary>
    public void PauseAll()
    {
        StatusCode status = NativeMethods.acacia_audio_source2d_pause_all(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D pause failed", status));
    }

    /// <summary>Resume every voice currently tracked by this component.</summary>
    public void ResumeAll()
    {
        StatusCode status = NativeMethods.acacia_audio_source2d_resume_all(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D resume failed", status));
    }

    /// <summary>Whether this component has at least one playing voice.</summary>
    public bool IsPlaying => ReadData().IsPlaying != 0;

    /// <summary>Default linear volume for new voices played by this component.</summary>
    public float Volume
    {
        get => ReadData().Volume;
        set
        {
            AudioGuards.RequireNonNegative(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Volume = value;
            WriteData(in data);
        }
    }

    /// <summary>Default pitch multiplier for new voices played by this component.</summary>
    public float Pitch
    {
        get => ReadData().Pitch;
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Pitch = value;
            WriteData(in data);
        }
    }

    /// <summary>Default stereo pan for new voices played by this component.</summary>
    public float Pan
    {
        get => ReadData().Pan;
        set
        {
            AudioGuards.RequirePan(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Pan = value;
            WriteData(in data);
        }
    }

    /// <summary>Whether new voices played by this component should loop by default.</summary>
    public bool Loop
    {
        get => ReadData().LoopEnabled != 0;
        set
        {
            FfiAudioSource data = ReadData();
            data.LoopEnabled = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Default spatial attenuation for new voices played by this component.</summary>
    public AudioAttenuation Attenuation
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
            };
        }
        set
        {
            value = AudioGuards.RequireAttenuation(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.MinDistance = value.MinDistance;
            data.MaxDistance = value.MaxDistance;
            data.FalloffModel = (byte)value.Mode;
            WriteData(in data);
        }
    }

    private AudioPlayOptions ApplyDefaults(in AudioPlayOptions options)
    {
        FfiAudioSource data = ReadData();

        return new AudioPlayOptions
        {
            Bus = options.Bus ?? new AudioBusId(data.BusId),
            Volume = options.Volume ?? data.Volume,
            Pitch = options.Pitch ?? data.Pitch,
            Pan = options.Pan ?? data.Pan,
            StartTime = options.StartTime,
            Loop = options.Loop ?? (data.LoopEnabled != 0),
            Priority = options.Priority,
            FadeIn = options.FadeIn,
            Attenuation = options.Attenuation ?? new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
            },
        };
    }

    private unsafe FfiAudioSource ReadData()
    {
        FfiAudioSource data;
        StatusCode status = NativeMethods.acacia_audio_source2d_get(Entity.Inner, (nint)(&data));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D read failed", status));
        AudioGuards.RequireSourceData(data, nameof(AudioSource2D));
        return data;
    }

    private unsafe void WriteData(in FfiAudioSource data)
    {
        AudioGuards.RequireSourceData(data, nameof(AudioSource2D));
        FfiAudioSource mutable = data;
        StatusCode status = NativeMethods.acacia_audio_source2d_set(Entity.Inner, (nint)(&mutable));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D write failed", status));
    }
}
