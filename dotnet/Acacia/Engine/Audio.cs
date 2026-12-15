using System.Numerics;

namespace Acacia.Engine;

/// <summary>Typed entry point for one-shot and spawned audio playback.</summary>
public static partial class Audio
{
    public static AudioCommandCapture CaptureCommands(AudioCommandCaptureOptions? options = null) =>
        AudioCommandCapture.Start(options);

    /// <summary>Fixed sidechain key delay in DSP samples, independent of callback length.</summary>
    public static int ModulationLatencyFrames
    {
        get
        {
            int frames = NativeMethods.acacia_audio_get_modulation_latency_frames();
            if (frames < 0) throw new InvalidOperationException(NativeErrors.Describe("Modulation latency read failed"));
            return frames;
        }
    }

    /// <summary>Play a loaded sound and return a lightweight voice handle.</summary>
    public static AudioVoice Play(AudioClipAsset sound, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options, nameof(options));

        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;

            StatusCode status = NativeMethods.acacia_audio_play(
                sound.Handle,
                (IntPtr)(&ffiOptions),
                scope.SpatializerName,
                scope.SpatializerLength,
                scope.Preset,
                scope.MarkerPositions,
                scope.MarkerCount,
                scope.Concurrency,
                scope.MixMatrix,
                scope.Ambisonic,
                scope.AttenuationCurve,
                scope.AttenuationCurveCount,
                (IntPtr)(&voiceId));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio play failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>
    /// Play an ACN/SN3D soundfield clip of <paramref name="order"/> (1 to 5), decoded to the mix layout.
    /// </summary>
    public static AudioVoice PlaySoundfield(AudioClipAsset clip, byte order, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(clip);
        EnsureUsableAsset(clip);
        RequireSoundfieldOrder(order, nameof(order));
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.MixMatrix is not null || options.Ambisonic is not null || options.Spatializer is not null)
            throw new ArgumentException(
                "Soundfield playback owns channel decoding and cannot use a point spatializer or a custom mix matrix.",
                nameof(options));

        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;

            StatusCode status = NativeMethods.acacia_audio_play_soundfield(
                clip.Handle,
                order,
                (IntPtr)(&ffiOptions),
                scope.SpatializerName,
                scope.SpatializerLength,
                scope.Preset,
                scope.MarkerPositions,
                scope.MarkerCount,
                scope.Concurrency,
                scope.MixMatrix,
                scope.Ambisonic,
                scope.AttenuationCurve,
                scope.AttenuationCurveCount,
                (IntPtr)(&voiceId));
            AudioInterop.Check(status, "Audio soundfield play failed");
            return new AudioVoice(voiceId);
        }
    }

    /// <summary>
    /// Rotate a playing ACN/SN3D soundfield voice of <paramref name="order"/> (1 to 5) in Ambisonics axes.
    /// </summary>
    public static void RotateSoundfield(AudioVoice voice, byte order, Quaternion rotation)
    {
        RequireSoundfieldOrder(order, nameof(order));
        if (!float.IsFinite(rotation.X) || !float.IsFinite(rotation.Y)
            || !float.IsFinite(rotation.Z) || !float.IsFinite(rotation.W)
            || rotation == new Quaternion())
            throw new ArgumentOutOfRangeException(nameof(rotation), "Rotation must be finite and nonzero.");

        StatusCode status = NativeMethods.acacia_audio_rotate_soundfield(
            voice.Id.NativeValue, order, rotation.X, rotation.Y, rotation.Z, rotation.W);
        AudioInterop.Check(status, "Audio soundfield rotation failed");
    }

    private static void RequireSoundfieldOrder(byte order, string paramName)
    {
        if (order < 1 || order > 5)
            throw new ArgumentOutOfRangeException(paramName, order, "Ambisonic order must be between 1 and 5.");
    }

    /// <summary>Create or attach a 3D audio source.</summary>
    public static AudioSource3D Spawn3D(AudioClipAsset sound, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (options.Playback.Placement.HasValue)
            throw new ArgumentException(
                "Spawned audio source owns voice placement; use AudioSpawnOptions.Placement instead.",
                nameof(options));

        if (options.Placement is { } placement)
        {
            AudioGuards.RequirePlacement(placement, nameof(options));
            switch (placement.Kind)
            {
                case AudioPlacement.KindAt3D:
                {
                    var source = CreateRuntimeSource3D(sound);
                    source.Transform3D.WorldPosition = placement.Position;
                    PlaySpawned(source, sound, options, destroyOwnedNode: true);
                    return source;
                }
                case AudioPlacement.KindAttached3D:
                {
                    EntityGuards.EnsureAlive(placement.Entity.Inner);
                    EnsureAudioSource3D(placement.Entity.Inner);
                    var source = new AudioSource3D(placement.Entity);
                    source.SetSound(sound);
                    PlaySpawned(source, sound, options, destroyOwnedNode: false);
                    return source;
                }
                default:
                    throw new ArgumentException("Spawn3D requires a 3D placement.", nameof(options));
            }
        }

        var origin = CreateRuntimeSource3D(sound);
        PlaySpawned(origin, sound, options, destroyOwnedNode: true);
        return origin;
    }

    /// <summary>Create or attach a 2D audio source.</summary>
    public static AudioSource2D Spawn2D(AudioClipAsset sound, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (options.Playback.Placement.HasValue)
            throw new ArgumentException(
                "Spawned audio source owns voice placement; use AudioSpawnOptions.Placement instead.",
                nameof(options));

        if (options.Placement is { } placement)
        {
            AudioGuards.RequirePlacement(placement, nameof(options));
            switch (placement.Kind)
            {
                case AudioPlacement.KindAt2D:
                {
                    var source = CreateRuntimeSource2D(sound);
                    source.Transform2D.LocalPosition = new Vector2(placement.Position.X, placement.Position.Y);
                    PlaySpawned(source, sound, options, destroyOwnedNode: true);
                    return source;
                }
                case AudioPlacement.KindAttached2D:
                {
                    EntityGuards.EnsureAlive(placement.Entity.Inner);
                    EnsureAudioSource2D(placement.Entity.Inner);
                    var source = new AudioSource2D(placement.Entity);
                    source.SetSound(sound);
                    PlaySpawned(source, sound, options, destroyOwnedNode: false);
                    return source;
                }
                default:
                    throw new ArgumentException("Spawn2D requires a 2D placement.", nameof(options));
            }
        }

        var origin = CreateRuntimeSource2D(sound);
        PlaySpawned(origin, sound, options, destroyOwnedNode: true);
        return origin;
    }

    public static unsafe void SetDefaultSpatializer(AudioSpatializer? spatializer)
    {
        if (spatializer is { } selection && string.IsNullOrWhiteSpace(selection.Name))
            throw new ArgumentException("Spatializer must name a registered renderer.", nameof(spatializer));
        byte[]? bytes = spatializer is { } renderer
            ? System.Text.Encoding.UTF8.GetBytes(renderer.Name) : null;
        fixed (byte* name = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_set_default_spatializer((IntPtr)name, bytes?.Length ?? 0),
                "Audio default spatializer change failed");
    }

    /// <summary>Pause or resume the global audio clock.</summary>
    public static bool Paused
    {
        get => AudioGuards.ReadBoolByte(NativeMethods.acacia_audio_get_paused(), nameof(Paused));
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
        get
        {
            float volume = NativeMethods.acacia_audio_get_master_volume();
            AudioGuards.RequireMasterVolume(volume, nameof(MasterVolume));
            return volume;
        }
        set
        {
            AudioGuards.RequireMasterVolume(value, nameof(value));
            StatusCode status = NativeMethods.acacia_audio_set_master_volume(value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio master volume change failed", status));
        }
    }

    /// <summary>Speed of sound in meters per second for spatial calculations.</summary>
    public static float SpeedOfSound
    {
        get
        {
            float speed = NativeMethods.acacia_audio_get_speed_of_sound();
            AudioGuards.RequirePositive(speed, nameof(SpeedOfSound));
            return speed;
        }
        set
        {
            AudioGuards.RequirePositive(value, nameof(value));
            StatusCode status = NativeMethods.acacia_audio_set_speed_of_sound(value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Audio speed-of-sound change failed", status));
        }
    }

    /// <summary>Current audio DSP clock time in seconds.</summary>
    public static double DspTime
    {
        get
        {
            double time = NativeMethods.acacia_audio_get_dsp_time();
            AudioGuards.RequireNonNegative(time, nameof(DspTime));
            return time;
        }
    }

    private static AudioSource3D CreateRuntimeSource3D(AudioClipAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);

        Entity entity = NativeMethods.acacia_node_create_with_dimension((byte)NodeDimension.D3);
        if (entity.Bits == 0)
            throw new InvalidOperationException("Audio runtime node creation failed.");

        EnsureAudioSource3D(entity);
        var source = new AudioSource3D(new EntityRef(entity));
        source.SetSound(sound);
        return source;
    }

    private static AudioSource2D CreateRuntimeSource2D(AudioClipAsset sound)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);

        Entity entity = NativeMethods.acacia_node_create_with_dimension((byte)NodeDimension.D2);
        if (entity.Bits == 0)
            throw new InvalidOperationException("Audio runtime node creation failed.");

        EnsureAudioSource2D(entity);
        var source = new AudioSource2D(new EntityRef(entity));
        source.SetSound(sound);
        return source;
    }

    private static void PlaySpawned(
        AudioSource3D source,
        AudioClipAsset sound,
        in AudioSpawnOptions options,
        bool destroyOwnedNode)
    {
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (!options.ShouldAutoPlay)
            return;

        source.Play(options.Playback);
        if (destroyOwnedNode && options.AutoDestroy && options.Playback.Looping != true && sound.Duration > 0.0)
            source.Node.DestroyAfter(TimeSpan.FromSeconds(sound.Duration));
    }

    private static void PlaySpawned(
        AudioSource2D source,
        AudioClipAsset sound,
        in AudioSpawnOptions options,
        bool destroyOwnedNode)
    {
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (!options.ShouldAutoPlay)
            return;

        source.Play(options.Playback);
        if (destroyOwnedNode && options.AutoDestroy && options.Playback.Looping != true && sound.Duration > 0.0)
            source.Node.DestroyAfter(TimeSpan.FromSeconds(sound.Duration));
    }

    private static void EnsureAudioSource3D(Entity entity)
    {
        StatusCode status = NativeMethods.acacia_audio_source3d_add(entity);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 3D add failed", status));
    }

    private static void EnsureAudioSource2D(Entity entity)
    {
        StatusCode status = NativeMethods.acacia_audio_source2d_add(entity);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Audio source 2D add failed", status));
    }

    private static void EnsureUsableAsset(AudioClipAsset sound)
    {
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");
    }
}
