using System.Numerics;

namespace Acacia.Engine;

/// <summary>Typed entry point for one-shot and spawned audio playback.</summary>
public static class Audio
{
    /// <summary>Play a loaded non-spatial sound and return a lightweight voice handle.</summary>
    public static AudioVoice Play(AudioAsset sound, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);

        unsafe
        {
            FfiAudioPlayOptions ffiOptions = FfiAudioPlayOptions.From(options);
            uint voiceId;

            StatusCode status = NativeMethods.acacia_audio_play(
                sound.Handle,
                (IntPtr)(&ffiOptions),
                (IntPtr)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio play failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>Play a loaded spatial sound at a world position and return a lightweight voice handle.</summary>
    public static AudioVoice PlayAt(AudioAsset sound, Vector3 position, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);

        unsafe
        {
            FfiAudioPlayOptions ffiOptions = FfiAudioPlayOptions.From(options);
            uint voiceId;
            var ffiPosition = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };

            StatusCode status = NativeMethods.acacia_audio_play_at(
                sound.Handle,
                ffiPosition,
                (IntPtr)(&ffiOptions),
                (IntPtr)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio play-at failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>Play a loaded spatial sound attached to an entity, adding an audio component when needed.</summary>
    public static AudioVoice PlayAttached(AudioAsset sound, EntityRef target, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioComponent(target.Inner);
        return PlayOnComponent(target.Inner, sound, options);
    }

    /// <summary>Create a runtime audio component at the world origin.</summary>
    public static AudioComponent Spawn(AudioAsset sound, in AudioSpawnOptions options = default)
    {
        var component = CreateRuntimeComponent(sound);
        PlaySpawned(component, sound, options, destroyOwnedNode: true);
        return component;
    }

    /// <summary>Create a runtime audio component at a world position.</summary>
    public static AudioComponent SpawnAt(AudioAsset sound, Vector3 position, in AudioSpawnOptions options = default)
    {
        var component = CreateRuntimeComponent(sound);
        component.Transform3D.WorldPosition = position;
        PlaySpawned(component, sound, options, destroyOwnedNode: true);
        return component;
    }

    /// <summary>Create or reuse an audio component attached to an entity.</summary>
    public static AudioComponent SpawnAttached(AudioAsset sound, EntityRef target, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioComponent(target.Inner);

        var component = new AudioComponent(target);
        component.SetSound(sound);
        PlaySpawned(component, sound, options, destroyOwnedNode: false);
        return component;
    }

    /// <summary>Pause or resume the global audio clock.</summary>
    public static bool Paused
    {
        get => NativeMethods.acacia_audio_get_paused() != 0;
        set
        {
            StatusCode status = NativeMethods.acacia_audio_set_paused(value ? (byte)1 : (byte)0);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio pause change failed", status));
        }
    }

    /// <summary>Global master volume multiplier.</summary>
    public static float MasterVolume
    {
        get => NativeMethods.acacia_audio_get_master_volume();
        set
        {
            StatusCode status = NativeMethods.acacia_audio_set_master_volume(value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio master volume change failed", status));
        }
    }

    /// <summary>Speed of sound in meters per second for spatial calculations.</summary>
    public static float SpeedOfSound
    {
        get => NativeMethods.acacia_audio_get_speed_of_sound();
        set
        {
            StatusCode status = NativeMethods.acacia_audio_set_speed_of_sound(value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio speed-of-sound change failed", status));
        }
    }

    /// <summary>Current audio DSP clock time in seconds.</summary>
    public static double DspTime => NativeMethods.acacia_audio_get_dsp_time();

    internal static AudioVoice PlayOnComponent(Entity entity, AudioAsset sound, in AudioPlayOptions options)
    {
        EnsureUsableAsset(sound);

        unsafe
        {
            FfiAudioPlayOptions ffiOptions = FfiAudioPlayOptions.From(options);
            uint voiceId;

            StatusCode status = NativeMethods.acacia_audio_component_play(
                entity,
                sound.Handle,
                (IntPtr)(&ffiOptions),
                (IntPtr)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio component play failed", status));

            return new AudioVoice(voiceId);
        }
    }

    private static AudioComponent CreateRuntimeComponent(AudioAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);

        Entity entity = NativeMethods.acacia_node_create();
        if (entity.Bits == 0)
            throw new InvalidOperationException("Audio runtime node creation failed.");

        EnsureAudioComponent(entity);
        var component = new AudioComponent(new EntityRef(entity));
        component.SetSound(sound);
        return component;
    }

    private static void PlaySpawned(
        AudioComponent component,
        AudioAsset sound,
        in AudioSpawnOptions options,
        bool destroyOwnedNode)
    {
        if (!options.ShouldAutoPlay)
            return;

        component.Play(options.Playback);
        if (destroyOwnedNode && options.AutoDestroy && options.Playback.Loop != true && sound.Duration > 0.0)
            component.Node.DestroyAfter(TimeSpan.FromSeconds(sound.Duration));
    }

    private static void EnsureAudioComponent(Entity entity)
    {
        StatusCode status = NativeMethods.acacia_audio_component_add(entity);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio component add failed", status));
    }

    private static void EnsureUsableAsset(AudioAsset sound)
    {
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");
    }
}
