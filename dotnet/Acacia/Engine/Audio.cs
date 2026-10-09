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

    /// <summary>Play a loaded non-spatial sound and return a lightweight voice handle.</summary>
    public static AudioVoice Play(AudioAsset sound, in AudioPlayOptions options = default)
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

    /// <summary>Play a loaded 3D spatial sound at a world position.</summary>
    public static AudioVoice PlayAt3D(AudioAsset sound, Vector3 position, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        AudioGuards.RequirePlayOptions(options, nameof(options));

        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;
            var ffiPosition = new Vec3 { X = position.X, Y = position.Y, Z = position.Z };

            StatusCode status = NativeMethods.acacia_audio_play_at(
                sound.Handle,
                ffiPosition,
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
                throw new InvalidOperationException(NativeErrors.Describe("Audio play-at 3D failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>Play a loaded 2D spatial sound at a world position.</summary>
    public static AudioVoice PlayAt2D(AudioAsset sound, Vector2 position, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        AudioGuards.RequirePlayOptions(options, nameof(options));

        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;
            var ffiPosition = new Vec2 { X = position.X, Y = position.Y };

            StatusCode status = NativeMethods.acacia_audio_play_at_2d(
                sound.Handle,
                ffiPosition,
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
                throw new InvalidOperationException(NativeErrors.Describe("Audio play-at 2D failed", status));

            return new AudioVoice(voiceId);
        }
    }

    /// <summary>Play a loaded spatial sound attached to a 3D audio source.</summary>
    public static AudioVoice PlayAttached3D(AudioAsset sound, EntityRef target, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioSource3D(target.Inner);
        return PlayOnSource3D(target.Inner, sound, options);
    }

    /// <summary>Play a loaded spatial sound attached to a 2D audio source.</summary>
    public static AudioVoice PlayAttached2D(AudioAsset sound, EntityRef target, in AudioPlayOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioSource2D(target.Inner);
        return PlayOnSource2D(target.Inner, sound, options);
    }

    /// <summary>Create a runtime 3D audio source at the world origin.</summary>
    public static AudioSource3D Spawn3D(AudioAsset sound, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        var source = CreateRuntimeSource3D(sound);
        PlaySpawned(source, sound, options, destroyOwnedNode: true);
        return source;
    }

    /// <summary>Create a runtime 3D audio source at a world position.</summary>
    public static AudioSource3D SpawnAt3D(AudioAsset sound, Vector3 position, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        var source = CreateRuntimeSource3D(sound);
        source.Transform3D.WorldPosition = position;
        PlaySpawned(source, sound, options, destroyOwnedNode: true);
        return source;
    }

    /// <summary>Create or reuse a 3D audio source attached to an entity.</summary>
    public static AudioSource3D SpawnAttached3D(AudioAsset sound, EntityRef target, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioSource3D(target.Inner);

        var source = new AudioSource3D(target);
        source.SetSound(sound);
        PlaySpawned(source, sound, options, destroyOwnedNode: false);
        return source;
    }

    /// <summary>Create a runtime 2D audio source at the world origin.</summary>
    public static AudioSource2D Spawn2D(AudioAsset sound, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        var source = CreateRuntimeSource2D(sound);
        PlaySpawned(source, sound, options, destroyOwnedNode: true);
        return source;
    }

    /// <summary>Create a runtime 2D audio source at a world position.</summary>
    public static AudioSource2D SpawnAt2D(AudioAsset sound, Vector2 position, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        var source = CreateRuntimeSource2D(sound);
        source.Transform2D.LocalPosition = position;
        PlaySpawned(source, sound, options, destroyOwnedNode: true);
        return source;
    }

    /// <summary>Create or reuse a 2D audio source attached to an entity.</summary>
    public static AudioSource2D SpawnAttached2D(AudioAsset sound, EntityRef target, in AudioSpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        EntityGuards.EnsureAlive(target.Inner);
        EnsureAudioSource2D(target.Inner);

        var source = new AudioSource2D(target);
        source.SetSound(sound);
        PlaySpawned(source, sound, options, destroyOwnedNode: false);
        return source;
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

    internal static AudioVoice PlayOnSource3D(Entity entity, AudioAsset sound, in AudioPlayOptions options)
    {
        return PlayOnSource(entity, sound, options, NativeMethods.acacia_audio_source3d_play, "Audio source 3D play failed");
    }

    internal static AudioVoice PlayOnSource2D(Entity entity, AudioAsset sound, in AudioPlayOptions options)
    {
        return PlayOnSource(entity, sound, options, NativeMethods.acacia_audio_source2d_play, "Audio source 2D play failed");
    }

    private delegate StatusCode SourcePlayFn(
        Entity entity,
        ulong assetHandle,
        IntPtr options,
        IntPtr spatializerPtr,
        uint spatializerLen,
        IntPtr preset,
        IntPtr markersPtr,
        uint markersLen,
        IntPtr concurrency,
        IntPtr mixMatrix,
        IntPtr ambisonic,
        IntPtr curvePtr,
        uint curveLen,
        IntPtr outVoiceId);

    private static AudioVoice PlayOnSource(
        Entity entity,
        AudioAsset sound,
        in AudioPlayOptions options,
        SourcePlayFn play,
        string errorPrefix)
    {
        AudioGuards.RequirePlayOptions(options, nameof(options));
        EnsureUsableAsset(sound);

        unsafe
        {
            using var scope = new AudioPlayScope(options);
            FfiAudioPlayOptions ffiOptions = scope.Value;
            uint voiceId;

            StatusCode status = play(
                entity,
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
                throw new InvalidOperationException(NativeErrors.Describe(errorPrefix, status));

            return new AudioVoice(voiceId);
        }
    }

    private static AudioSource3D CreateRuntimeSource3D(AudioAsset sound)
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

    private static AudioSource2D CreateRuntimeSource2D(AudioAsset sound)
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
        AudioAsset sound,
        in AudioSpawnOptions options,
        bool destroyOwnedNode)
    {
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (!options.ShouldAutoPlay)
            return;

        source.Play(options.Playback);
        if (destroyOwnedNode && options.AutoDestroy && options.Playback.Loop != true && sound.Duration > 0.0)
            source.Node.DestroyAfter(TimeSpan.FromSeconds(sound.Duration));
    }

    private static void PlaySpawned(
        AudioSource2D source,
        AudioAsset sound,
        in AudioSpawnOptions options,
        bool destroyOwnedNode)
    {
        AudioGuards.RequirePlayOptions(options.Playback, nameof(options));
        if (!options.ShouldAutoPlay)
            return;

        source.Play(options.Playback);
        if (destroyOwnedNode && options.AutoDestroy && options.Playback.Loop != true && sound.Duration > 0.0)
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

    private static void EnsureUsableAsset(AudioAsset sound)
    {
        if (sound.Id.IsEmpty)
            throw new InvalidOperationException("Audio asset has no stable ID.");
        if (sound.Handle == 0)
            throw new InvalidOperationException("Audio asset has no loaded handle.");
    }
}
