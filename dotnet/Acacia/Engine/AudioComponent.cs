namespace Acacia.Engine;

/// <summary>Controllable audio source component attached to a node.</summary>
public sealed class AudioComponent : Component3D
{
    internal AudioComponent(EntityRef entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity.Inner);
    }

    /// <summary>Whether this component has a default sound assigned.</summary>
    public bool HasSound => NativeMethods.acacia_audio_component_has_sound(Entity.Inner) != 0;

    /// <summary>Default bus route for sounds played by this component.</summary>
    public AudioBusId Bus
    {
        get => new(ReadData().BusId);
        set
        {
            FfiAudioComponent data = ReadData();
            data.BusId = value.Value;
            WriteData(in data);
        }
    }

    /// <summary>Play this component's assigned sound and return a controllable voice.</summary>
    public AudioVoice Play(in AudioPlayOptions options = default)
    {
        var merged = ApplyDefaults(options);
        unsafe
        {
            FfiAudioPlayOptions ffiOptions = FfiAudioPlayOptions.From(merged);
            uint voiceId;
            StatusCode status = NativeMethods.acacia_audio_component_play(
                Entity.Inner,
                0,
                (nint)(&ffiOptions),
                (nint)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio component play failed", status));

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

        StatusCode status = NativeMethods.acacia_audio_component_set_sound(Entity.Inner, sound.Handle);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component sound assignment failed", status));
    }

    /// <summary>Clear the default sound used by <see cref="Play"/>.</summary>
    public void ClearSound()
    {
        StatusCode status = NativeMethods.acacia_audio_component_clear_sound(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component sound clear failed", status));
    }

    /// <summary>Stop every voice currently tracked by this component.</summary>
    public void StopAll(float fadeSeconds = 0f)
    {
        StatusCode status = NativeMethods.acacia_audio_component_stop_all(
            Entity.Inner,
            AudioVoice.SecondsToMilliseconds(fadeSeconds));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component stop failed", status));
    }

    /// <summary>Pause every voice currently tracked by this component.</summary>
    public void PauseAll()
    {
        StatusCode status = NativeMethods.acacia_audio_component_pause_all(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component pause failed", status));
    }

    /// <summary>Resume every voice currently tracked by this component.</summary>
    public void ResumeAll()
    {
        StatusCode status = NativeMethods.acacia_audio_component_resume_all(Entity.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component resume failed", status));
    }

    /// <summary>Whether this component has at least one playing voice.</summary>
    public bool IsPlaying => ReadData().IsPlaying != 0;

    /// <summary>Default linear volume for new voices played by this component.</summary>
    public float Volume
    {
        get => ReadData().Volume;
        set
        {
            FfiAudioComponent data = ReadData();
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
            FfiAudioComponent data = ReadData();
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
            FfiAudioComponent data = ReadData();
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
            FfiAudioComponent data = ReadData();
            data.LoopEnabled = value ? (byte)1 : (byte)0;
            WriteData(in data);
        }
    }

    /// <summary>Default spatial attenuation for new voices played by this component.</summary>
    public AudioAttenuation Attenuation
    {
        get
        {
            FfiAudioComponent data = ReadData();
            return new AudioAttenuation
            {
                MinDistance = data.MinDistance,
                MaxDistance = data.MaxDistance,
                Mode = (AudioAttenuationMode)data.FalloffModel,
            };
        }
        set
        {
            FfiAudioComponent data = ReadData();
            data.MinDistance = value.EffectiveMinDistance;
            data.MaxDistance = value.EffectiveMaxDistance;
            data.FalloffModel = (byte)value.Mode;
            WriteData(in data);
        }
    }

    private AudioPlayOptions ApplyDefaults(in AudioPlayOptions options)
    {
        FfiAudioComponent data = ReadData();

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

    private unsafe FfiAudioComponent ReadData()
    {
        FfiAudioComponent data;
        StatusCode status = NativeMethods.acacia_audio_component_get(Entity.Inner, (nint)(&data));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component read failed", status));
        return data;
    }

    private unsafe void WriteData(in FfiAudioComponent data)
    {
        FfiAudioComponent mutable = data;
        StatusCode status = NativeMethods.acacia_audio_component_set(Entity.Inner, (nint)(&mutable));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component write failed", status));
    }
}
