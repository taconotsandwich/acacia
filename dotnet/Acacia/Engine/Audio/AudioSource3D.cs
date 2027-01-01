using System.Numerics;

namespace Acacia.Engine.Audio;

/// <summary>Controllable audio source component attached to a node.</summary>
public sealed partial class AudioSource3D : Component3D
{
    private static readonly AudioSourceVtable Vtable = new(
        is3D: true,
        nameof(AudioSource3D),
        "Audio source 3D",
        NativeMethods.acacia_audio_source3d_has_sound,
        NativeMethods.acacia_audio_source3d_play,
        NativeMethods.acacia_audio_source3d_set_sound,
        NativeMethods.acacia_audio_source3d_clear_sound,
        NativeMethods.acacia_audio_source3d_stop_all,
        NativeMethods.acacia_audio_source3d_pause_all,
        NativeMethods.acacia_audio_source3d_resume_all,
        NativeMethods.acacia_audio_source3d_get,
        NativeMethods.acacia_audio_source3d_set
    );

    private AudioSourceCore? _core;

    private AudioSourceCore Core => _core ??= new(Entity, Vtable);

    internal AudioSource3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>Whether this component has a default sound assigned.</summary>
    public bool HasSound => Core.HasSound;

    /// <summary>Default bus route for sounds played by this component.</summary>
    public AudioBusId Bus
    {
        get => Core.Bus;
        set => Core.Bus = value;
    }

    /// <summary>Play this component's assigned sound with its settings and return a controllable voice.</summary>
    public AudioVoice Play() => Core.Play();

    internal AudioPlayOptions PlayOptions => Core.PlayOptions;

    /// <summary>
    /// Play this component's assigned sound as <paramref name="options"/> says. They replace every playback setting of
    /// the component, which gives only the position.
    /// </summary>
    public AudioVoice Play(in AudioPlayOptions options) => Core.Play(in options);

    /// <summary>Assign the default sound used by <see cref="Play()"/>.</summary>
    public void SetSound(AudioClipAsset sound) => Core.SetSound(sound);

    /// <summary>Clear the default sound used by <see cref="Play()"/>.</summary>
    public void ClearSound() => Core.ClearSound();

    /// <summary>Stop every voice currently tracked by this component.</summary>
    public void StopAll(float fadeSeconds = 0f) => Core.StopAll(fadeSeconds);

    /// <summary>Pause every voice currently tracked by this component.</summary>
    public void PauseAll() => Core.PauseAll();

    /// <summary>Resume every voice currently tracked by this component.</summary>
    public void ResumeAll() => Core.ResumeAll();

    /// <summary>Whether this component has at least one playing voice.</summary>
    public bool IsPlaying => Core.IsPlaying;

    /// <summary>Listener slots this component's voices are heard through, and how they blend.</summary>
    public AudioListenerSelection Listeners
    {
        get => Core.Listeners;
        set => Core.Listeners = value;
    }

    /// <summary>Default linear volume for new voices played by this component.</summary>
    public float Volume
    {
        get => Core.Volume;
        set => Core.Volume = value;
    }

    /// <summary>Default playback rate multiplier for new voices played by this component.</summary>
    public float PlaybackRate
    {
        get => Core.PlaybackRate;
        set => Core.PlaybackRate = value;
    }

    /// <summary>
    /// Initial tempo, transposition and quality for new voices. Change the returned voice to control an existing
    /// playback.
    /// </summary>
    public AudioTimeStretchOptions TimeStretch
    {
        get => Core.TimeStretch;
        set => Core.TimeStretch = value;
    }

    /// <summary>Default stereo pan for new voices played by this component.</summary>
    public float Pan
    {
        get => Core.Pan;
        set => Core.Pan = value;
    }

    /// <summary>Whether new voices played by this component should loop by default.</summary>
    public bool Looping
    {
        get => Core.Looping;
        set => Core.Looping = value;
    }

    /// <summary>Default spatial attenuation for new voices played by this component.</summary>
    public AudioAttenuation Attenuation
    {
        get => Core.Attenuation;
        set => Core.Attenuation = value;
    }

    public AudioCone? Cone
    {
        get => Core.GetCone(Vector3.Transform(Vector3.UnitZ, Transform3D.GetWorldTransform().Rotation));
        set => Core.SetCone(value);
    }

    public float Occlusion
    {
        get => Core.Occlusion;
        set => Core.Occlusion = value;
    }

    public float Obstruction
    {
        get => Core.Obstruction;
        set => Core.Obstruction = value;
    }
}
