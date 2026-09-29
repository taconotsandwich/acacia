namespace Acacia.Engine;

/// <summary>Controllable audio source component attached to a node.</summary>
public sealed partial class AudioSource2D : Component2D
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
        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;
            StatusCode status = NativeMethods.acacia_audio_source2d_play(
                Entity.Inner,
                0,
                (nint)(&ffiOptions),
                scope.SpatializerName,
                scope.SpatializerLength,
                scope.Preset,
                scope.MarkerPositions,
                scope.MarkerCount,
                scope.Concurrency,
                scope.MixMatrix,
                scope.Ambisonic,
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

    /// <summary>Listener slots this component's voices are heard through, and how they blend.</summary>
    public AudioListenerSelection Listeners
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new(data.ListenerMask, (AudioListenerBlend)data.ListenerBlend);
        }
        set
        {
            value.Validate();
            FfiAudioSource data = ReadData();
            data.ListenerMask = value.Mask;
            data.ListenerBlend = (byte)value.Blend;
            WriteData(in data);
        }
    }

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

    /// <summary>Default playback rate multiplier for new voices played by this component.</summary>
    public float PlaybackRate
    {
        get => ReadData().PlaybackRate;
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.PlaybackRate = value;
            WriteData(in data);
        }
    }

    /// <summary>Initial tempo, transposition and quality for new voices. Change the returned voice to control an existing playback.</summary>
    public AudioTimeStretchOptions TimeStretch
    {
        get
        {
            FfiAudioSource data = ReadData();
            return new(data.Tempo, data.TransposeSemitones, (AudioTimeStretchQuality)data.TimeStretchQuality);
        }
        set
        {
            value.Validate();
            FfiAudioSource data = ReadData();
            data.Tempo = value.Tempo;
            data.TransposeSemitones = value.TransposeSemitones;
            data.TimeStretchQuality = (byte)value.Quality;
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

    public AudioCone? Cone
    {
        get
        {
            FfiAudioSource data = ReadData();
            return data.ConeEnabled == 0 ? null : new AudioCone
            {
                InnerAngle = data.ConeInnerAngle, OuterAngle = data.ConeOuterAngle, OuterGain = data.ConeOuterGain,
                Forward = new System.Numerics.Vector3(-MathF.Sin(Transform2D.WorldRotation), MathF.Cos(Transform2D.WorldRotation), 0f),
            };
        }
        set
        {
            value?.Validate();
            FfiAudioSource data = ReadData();
            AudioCone cone = value ?? AudioCone.Omnidirectional;
            data.ConeEnabled = value.HasValue ? (byte)1 : (byte)0;
            data.ConeInnerAngle = cone.InnerAngle;
            data.ConeOuterAngle = cone.OuterAngle;
            data.ConeOuterGain = cone.OuterGain;
            WriteData(in data);
        }
    }

    public float Occlusion
    {
        get => ReadData().Occlusion;
        set
        {
            AudioGuards.RequireMasterVolume(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Occlusion = value;
            WriteData(in data);
        }
    }

    public float Obstruction
    {
        get => ReadData().Obstruction;
        set
        {
            AudioGuards.RequireMasterVolume(value, nameof(value));
            FfiAudioSource data = ReadData();
            data.Obstruction = value;
            WriteData(in data);
        }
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
