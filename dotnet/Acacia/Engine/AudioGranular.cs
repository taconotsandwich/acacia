using System.Numerics;

namespace Acacia.Engine;

public enum AudioGrainEnvelope : byte { Hann, Triangle, Sine, Trapezoid }

/// <summary>Bounded grain generator. Live changes affect future grains. Rate zero scrubs; negative rate scans backward independently of grain pitch.</summary>
public readonly record struct AudioGranularOptions
{
    public AudioGranularOptions() { }
    /// <summary>Preallocated pool size, 1..1024; fixed for this voice's lifetime.</summary>
    public ushort MaxGrains { get; init; } = 64;
    public float GrainsPerSecond { get; init; } = 20;
    public float GrainSeconds { get; init; } = 0.1f;
    public float DurationSpread { get; init; } = 0;
    public float PositionSpreadSeconds { get; init; } = 0;
    public float GrainPitch { get; init; } = 1;
    public float PitchSpreadSemitones { get; init; } = 0;
    public float Pan { get; init; } = 0;
    public float PanSpread { get; init; } = 0;
    public float Volume { get; init; } = 1;
    public float VolumeSpread { get; init; } = 0;
    public float Probability { get; init; } = 1;
    public float PlaybackRate { get; init; } = 1;
    public uint Seed { get; init; } = 0x9E3779B9;
    public AudioGrainEnvelope Envelope { get; init; } = AudioGrainEnvelope.Hann;
    public bool Looping { get; init; } = true;

    internal FfiAudioGranularOptions ToNative()
    {
        if (MaxGrains is < 1 or > 1024) throw new ArgumentOutOfRangeException(nameof(MaxGrains));
        if (!EnumGuards.IsDefined(Envelope)) throw new ArgumentOutOfRangeException(nameof(Envelope));
        Range(GrainsPerSecond, 0f, 1000f, nameof(GrainsPerSecond));
        Range(GrainSeconds, 0.001f, 10f, nameof(GrainSeconds));
        Range(DurationSpread, 0f, 1f, nameof(DurationSpread));
        Range(PositionSpreadSeconds, 0f, 600f, nameof(PositionSpreadSeconds));
        Range(GrainPitch, -4f, 4f, nameof(GrainPitch));
        Range(PitchSpreadSemitones, 0f, 48f, nameof(PitchSpreadSemitones));
        Range(Pan, -1f, 1f, nameof(Pan));
        Range(PanSpread, 0f, 1f, nameof(PanSpread));
        Range(Volume, 0f, 4f, nameof(Volume));
        Range(VolumeSpread, 0f, 4f, nameof(VolumeSpread));
        Range(Probability, 0f, 1f, nameof(Probability));
        Range(PlaybackRate, -16f, 16f, nameof(PlaybackRate));
        return new FfiAudioGranularOptions {
            GrainsPerSecond = GrainsPerSecond,
            GrainSeconds = GrainSeconds,
            DurationSpread = DurationSpread,
            PositionSpreadSeconds = PositionSpreadSeconds,
            GrainPitch = GrainPitch,
            PitchSpreadSemitones = PitchSpreadSemitones,
            Pan = Pan,
            PanSpread = PanSpread,
            Volume = Volume,
            VolumeSpread = VolumeSpread,
            Probability = Probability,
            PlaybackRate = PlaybackRate,
            Seed = Seed,
            MaxGrains = MaxGrains,
            Envelope = (byte)Envelope,
            Looping = (byte)(Looping ? 1 : 0),
        };
    }

    internal static AudioGranularOptions From(FfiAudioGranularOptions value) => new() {
        GrainsPerSecond = value.GrainsPerSecond,
        GrainSeconds = value.GrainSeconds,
        DurationSpread = value.DurationSpread,
        PositionSpreadSeconds = value.PositionSpreadSeconds,
        GrainPitch = value.GrainPitch,
        PitchSpreadSemitones = value.PitchSpreadSemitones,
        Pan = value.Pan,
        PanSpread = value.PanSpread,
        Volume = value.Volume,
        VolumeSpread = value.VolumeSpread,
        Probability = value.Probability,
        PlaybackRate = value.PlaybackRate,
        Seed = value.Seed,
        MaxGrains = value.MaxGrains,
        Envelope = (AudioGrainEnvelope)value.Envelope,
        Looping = value.Looping != 0,
    };
    private static void Range(float value, float min, float max, string name)
    {
        if (!float.IsFinite(value) || value < min || value > max) throw new ArgumentOutOfRangeException(name);
    }
}

public readonly record struct AudioGranularStatus(double PlayheadSeconds, uint ActiveGrains, ulong DroppedGrains);

public static partial class Audio
{
    public static AudioVoice PlayGranular(AudioAsset sound, AudioGranularOptions? granular = null, in AudioPlayOptions options = default) =>
        StartGranular(sound, granular, options, 0, default, null);

    public static AudioVoice PlayGranularAt2D(AudioAsset sound, AudioGranularOptions granular, Vector2 position, in AudioPlayOptions options = default)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return StartGranular(sound, granular, options, 2, new Vector3(position, 0), null);
    }
    public static AudioVoice PlayGranularAt3D(AudioAsset sound, AudioGranularOptions granular, Vector3 position, in AudioPlayOptions options = default)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return StartGranular(sound, granular, options, 3, position, null);
    }
    public static AudioVoice PlayGranularAttached2D(AudioAsset sound, AudioGranularOptions granular, EntityRef entity, in AudioPlayOptions options = default) =>
        StartGranular(sound, granular, options, 2, default, entity);
    public static AudioVoice PlayGranularAttached3D(AudioAsset sound, AudioGranularOptions granular, EntityRef entity, in AudioPlayOptions options = default) =>
        StartGranular(sound, granular, options, 3, default, entity);

    private static unsafe AudioVoice StartGranular(AudioAsset sound, AudioGranularOptions? granular, in AudioPlayOptions options,
        byte dimension, Vector3 position, EntityRef? attached)
    {
        FfiAudioGranularOptions generator = (granular ?? new AudioGranularOptions()).ToNative();
        ArgumentNullException.ThrowIfNull(sound);
        EnsureUsableAsset(sound);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.StartTime is { } start && start != 0 || options.Loop == true || options.LoopRegion.HasValue)
            throw new ArgumentException("Use granular looping and seek controls.", nameof(options));
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        uint voice;
        StatusCode status = attached is { } entity
            ? NativeMethods.acacia_audio_play_granular_attached(sound.Handle, (IntPtr)(&generator), (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, entity.Inner, dimension, (IntPtr)(&voice))
            : dimension != 0
                ? NativeMethods.acacia_audio_play_granular_at(sound.Handle, (IntPtr)(&generator), (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, dimension, position.X, position.Y, position.Z, (IntPtr)(&voice))
                : NativeMethods.acacia_audio_play_granular(sound.Handle, (IntPtr)(&generator), (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, (IntPtr)(&voice));
        AudioInterop.Check(status, "Granular creation failed");
        return new AudioVoice(voice);
    }
}

public readonly partial struct AudioVoice
{
    /// <summary>Last accepted grain configuration. Pool capacity cannot be changed.</summary>
    public unsafe AudioGranularOptions Granular
    {
        get {
            FfiAudioGranularOptions value;
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_granular(Id.NativeValue, (IntPtr)(&value)), "Granular read failed");
            return AudioGranularOptions.From(value);
        }
        set {
            FfiAudioGranularOptions native = value.ToNative();
            AudioInterop.Check(NativeMethods.acacia_audio_voice_set_granular(Id.NativeValue, (IntPtr)(&native)), "Granular change failed");
        }
    }
    /// <summary>Source playhead and grain pool state from the last render block. Position is independent of the voice's elapsed time.</summary>
    public unsafe AudioGranularStatus GranularStatus
    {
        get {
            FfiAudioGranularStatus value;
            AudioInterop.Check(NativeMethods.acacia_audio_voice_get_granular_status(Id.NativeValue, (IntPtr)(&value)), "Granular status failed");
            return new(value.PlayheadSeconds, value.ActiveGrains, value.DroppedGrains);
        }
    }
    /// <summary>Move future grain origins, optionally interpolating. Existing grains finish normally.</summary>
    public void SeekGranular(double seconds, float interpolationSeconds = 0)
    {
        if (!double.IsFinite(seconds) || seconds < 0) throw new ArgumentOutOfRangeException(nameof(seconds));
        if (!float.IsFinite(interpolationSeconds) || interpolationSeconds < 0 || interpolationSeconds > 600)
            throw new ArgumentOutOfRangeException(nameof(interpolationSeconds));
        AudioInterop.Check(NativeMethods.acacia_audio_voice_seek_granular(Id.NativeValue, seconds, interpolationSeconds), "Granular seek failed");
    }
}
