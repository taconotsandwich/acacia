using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>Stable generated identifier for an audio mixer bus.</summary>
public readonly record struct AudioBusId(uint Value)
{
    /// <summary>Root master output bus.</summary>
    public static AudioBusId Master => new(0);
    /// <summary>Default music bus.</summary>
    public static AudioBusId Music => new(1);
    /// <summary>Default sound-effects bus.</summary>
    public static AudioBusId Sfx => new(2);
    /// <summary>Default voice/dialogue bus.</summary>
    public static AudioBusId Voice => new(3);
    /// <summary>Default user-interface bus.</summary>
    public static AudioBusId Ui => new(4);
}

/// <summary>Runtime identifier for a playing audio voice.</summary>
public readonly record struct AudioVoiceId(uint Value)
{
    public bool IsEmpty => Value == 0;

    public static AudioVoiceId Empty => default;

    internal uint NativeValue
    {
        get
        {
            if (IsEmpty)
                throw new InvalidOperationException("Audio voice handle is empty.");
            return Value - 1u;
        }
    }

    internal static AudioVoiceId FromNative(uint value) => new(checked(value + 1u));
}

/// <summary>Playback state for a runtime audio voice.</summary>
public enum AudioPlaybackState : byte
{
    Invalid = 0,
    Playing = 1,
    Paused = 2,
    Stopping = 3,
    Virtualized = 4,
    Finished = 5,
}

/// <summary>How an audio clip is represented by the runtime asset system.</summary>
public enum AudioClipLoadType : byte
{
    Buffer = 0,
    Streaming = 1,
}

/// <summary>Distance attenuation model for spatial audio.</summary>
public enum AudioAttenuationMode : byte
{
    Linear = 0,
    Inverse = 1,
    InverseSquared = 2,
    Logarithmic = 3,
    Custom = 4,
}

public enum FadeShape : byte
{
    Linear,
    EaseIn,
    EaseOut,
    SCurve,
}

public enum StealingMode : byte
{
    Oldest = 0,
    Quietest = 1,
    None = 2,
}

public enum SelectionMode : byte
{
    Random = 0,
    Sequential = 1,
    Shuffle = 2,
    RandomNoRepeat = 3,
}

/// <summary>Fade duration and curve.</summary>
public readonly record struct AudioFade
{
    /// <summary>Fade duration in seconds.</summary>
    public float Seconds { get; init; }
    public FadeShape Shape { get; init; }

    public static AudioFade Immediate => default;

    public static AudioFade Linear(float seconds) => Create(seconds, FadeShape.Linear);
    public static AudioFade EaseIn(float seconds) => Create(seconds, FadeShape.EaseIn);
    public static AudioFade EaseOut(float seconds) => Create(seconds, FadeShape.EaseOut);
    public static AudioFade SCurve(float seconds) => Create(seconds, FadeShape.SCurve);

    private static AudioFade Create(float seconds, FadeShape shape)
    {
        AudioGuards.RequireFade(new AudioFade { Seconds = seconds, Shape = shape }, nameof(seconds));
        return new AudioFade
        {
            Seconds = seconds,
            Shape = shape,
        };
    }
}

/// <summary>The source frames <see cref="Start"/> (inclusive) to <see cref="End"/> (exclusive) a voice loops over.</summary>
public readonly record struct AudioLoopRegion(ulong Start, ulong End);

/// <summary>Spatial falloff settings for a sound.</summary>
public readonly record struct AudioAttenuationPoint(float Distance, float Gain);

public readonly record struct AudioAttenuation
{
    /// <summary>Distance where attenuation begins.</summary>
    public float MinDistance { get; init; }
    /// <summary>Distance where attenuation reaches its minimum gain.</summary>
    public float MaxDistance { get; init; }
    /// <summary>Distance falloff model.</summary>
    public AudioAttenuationMode Mode { get; init; }
    public IReadOnlyList<AudioAttenuationPoint>? Curve { get; init; }

    internal static unsafe AudioAttenuationPoint[] ReadCurve(EntityRef entity, bool spatial3D)
    {
        int count = spatial3D
            ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity.Inner, IntPtr.Zero, 0)
            : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity.Inner, IntPtr.Zero, 0);
        if (count < 0) throw new InvalidOperationException(NativeErrors.Describe("Audio attenuation read failed"));
        FfiAudioAttenuationPoint[] points = new FfiAudioAttenuationPoint[count];
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            int copied = spatial3D
                ? NativeMethods.acacia_audio_source3d_get_attenuation_curve(entity.Inner, (IntPtr)buffer, count)
                : NativeMethods.acacia_audio_source2d_get_attenuation_curve(entity.Inner, (IntPtr)buffer, count);
            if (copied < 0) throw new InvalidOperationException(NativeErrors.Describe("Audio attenuation read failed"));
            if (copied != count) throw new InvalidOperationException("Audio attenuation changed while being read.");
        }
        return points.Select(point => new AudioAttenuationPoint(point.Distance, point.Gain)).ToArray();
    }

    internal unsafe void WriteSource(EntityRef entity, bool spatial3D)
    {
        AudioGuards.RequireAttenuation(this, nameof(AudioAttenuation));
        var snapshot = this with { Curve = Curve?.ToArray() };
        AudioGuards.RequireAttenuation(snapshot, nameof(AudioAttenuation));
        FfiAudioAttenuationPoint[] points = snapshot.Curve?.Select(point => new FfiAudioAttenuationPoint {
            Distance = point.Distance, Gain = point.Gain,
        }).ToArray() ?? [];
        fixed (FfiAudioAttenuationPoint* buffer = points)
        {
            StatusCode status = spatial3D
                ? NativeMethods.acacia_audio_source3d_set_attenuation(entity.Inner, MinDistance, MaxDistance, (byte)Mode, (IntPtr)buffer, (uint)points.Length)
                : NativeMethods.acacia_audio_source2d_set_attenuation(entity.Inner, MinDistance, MaxDistance, (byte)Mode, (IntPtr)buffer, (uint)points.Length);
            AudioInterop.Check(status, "Audio attenuation write failed");
        }
    }

    public static AudioAttenuation Default => new()
    {
        MinDistance = 1f,
        MaxDistance = 100f,
        Mode = AudioAttenuationMode.InverseSquared,
    };

}

/// <summary>Where a spatial audio voice or event plays in the world.</summary>
public readonly record struct AudioPlacement
{
    internal const byte KindAt2D = 1;
    internal const byte KindAt3D = 2;
    internal const byte KindAttached2D = 3;
    internal const byte KindAttached3D = 4;

    internal byte Kind { get; }
    internal Vector3 Position { get; }
    internal EntityRef Entity { get; }

    private AudioPlacement(byte kind, Vector3 position, EntityRef entity)
    {
        Kind = kind;
        Position = position;
        Entity = entity;
    }

    public static AudioPlacement At2D(Vector2 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return new AudioPlacement(KindAt2D, new Vector3(position.X, position.Y, 0f), default);
    }

    public static AudioPlacement At3D(Vector3 position)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position));
        return new AudioPlacement(KindAt3D, position, default);
    }

    public static AudioPlacement Attached2D(EntityRef entity) =>
        new AudioPlacement(KindAttached2D, default, entity);

    public static AudioPlacement Attached3D(EntityRef entity) =>
        new AudioPlacement(KindAttached3D, default, entity);

    internal FfiAudioPlacement ToFfi() => new()
    {
        Entity = Entity.Inner,
        X = Position.X,
        Y = Position.Y,
        Z = Position.Z,
        Kind = Kind,
    };
}

/// <summary>Per-play overrides for one audio playback request.</summary>
public readonly record struct AudioPlayOptions
{
    public AudioChannelMixMatrix? MixMatrix { get; init; }
    public AudioAmbisonicOptions? Ambisonic { get; init; }
    public AudioListenerSelection? Listeners { get; init; }
    public AudioConcurrencyOptions? Concurrency { get; init; }
    public AudioTimeStretchOptions? TimeStretch { get; init; }
    public AudioPreset? Preset { get; init; }
    public AudioSpatializer? Spatializer { get; init; }
    /// <summary>Bus route override.</summary>
    public AudioBusId? Bus { get; init; }
    /// <summary>Linear volume override.</summary>
    public float? Volume { get; init; }
    /// <summary>Coupled source speed and pitch multiplier, clamped to 1/16..4. Use TimeStretch for independent control.</summary>
    public float? PlaybackRate { get; init; }
    /// <summary>Stereo pan override, from -1.0 left to 1.0 right.</summary>
    public float? Pan { get; init; }
    /// <summary>Start position in seconds.</summary>
    public float? StartTime { get; init; }
    /// <summary>Looping override.</summary>
    public bool? Looping { get; init; }
    /// <summary>Source frame loop bounds, with an exclusive end. Supplying a region enables looping.</summary>
    public AudioLoopRegion? LoopRegion { get; init; }
    /// <summary>Marker positions in source seconds. A nonempty list replaces imported clip cues; marker indices refer to this list.</summary>
    public IReadOnlyList<float>? MarkerPositions { get; init; }
    /// <summary>Use imported clip cues when MarkerPositions is empty. Defaults to true; marker indices refer to AudioClipAsset.Cues.</summary>
    public bool? UseClipMarkers { get; init; }
    /// <summary>Voice priority. Higher values are retained first under voice pressure.</summary>
    public byte? Priority { get; init; }
    /// <summary>Fade-in applied when the voice starts.</summary>
    public AudioFade? FadeIn { get; init; }
    /// <summary>Spatial attenuation override.</summary>
    public AudioAttenuation? Attenuation { get; init; }
    public AudioCone? Cone { get; init; }
    public AudioOcclusion? Occlusion { get; init; }
    public AudioPlacement? Placement { get; init; }
    public AudioScheduledTime? StartAt { get; init; }
    /// <summary>Retain the next grid position, following tempo edits until playback starts. None plays immediately.</summary>
    public Quantization? Quantize { get; init; }
    public byte? QuantizeBeatMultiple { get; init; }
}

/// <summary>Options for creating an audio source through <see cref="Audio.Spawn3D"/> or <see cref="Audio.Spawn2D"/>.</summary>
public readonly record struct AudioSpawnOptions
{
    /// <summary>Where to spawn or attach the audio source.</summary>
    public AudioPlacement? Placement { get; init; }
    /// <summary>Whether the spawned component should begin playback immediately. Defaults to true.</summary>
    public bool? AutoPlay { get; init; }
    /// <summary>Whether a runtime node owned by the spawned audio component should be destroyed after non-looping playback.</summary>
    public bool AutoDestroy { get; init; }
    /// <summary>Playback options used when <see cref="AutoPlay"/> is true.</summary>
    public AudioPlayOptions Playback { get; init; }

    internal bool ShouldAutoPlay => AutoPlay ?? true;
}

[Flags]
internal enum FfiAudioPlayOptionFlags : uint
{
    None = 0,
    Bus = 1u << 0,
    Volume = 1u << 1,
    PlaybackRate = 1u << 2,
    Pan = 1u << 3,
    StartTime = 1u << 4,
    Looping = 1u << 5,
    Priority = 1u << 6,
    FadeIn = 1u << 7,
    Attenuation = 1u << 8,
    Cone = 1u << 9,
    Occlusion = 1u << 10,
    StartSample = 1u << 11,
    MusicalStart = 1u << 16,
    Spatializer = 1u << 12,
    IgnoreClipMarkers = 1u << 13,
    LoopRegion = 1u << 14,
    TimeStretch = 1u << 15,
    Listeners = 1u << 17,
    Placement = 1u << 18,
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiAudioPlayOptions
{
    public uint Flags;
    public uint BusId;
    public float Volume;
    public float PlaybackRate;
    public float Pan;
    public float StartTime;
    public byte Looping;
    public byte Priority;
    public byte AttenuationMode;
    public byte FadeInShape;
    public float FadeInSeconds;
    public float AttenuationMinDistance;
    public float AttenuationMaxDistance;
    public float ConeInnerAngle;
    public float ConeOuterAngle;
    public float ConeOuterGain;
    public float ConeForwardX;
    public float ConeForwardY;
    public float ConeForwardZ;
    public float Occlusion;
    public float Obstruction;
    public ulong StartSample;
    public ulong LoopStart;
    public ulong LoopEnd;
    public float Tempo;
    public float TransposeSemitones;
    public byte TimeStretchQuality;
    public byte ListenerMask;
    public byte ListenerBlend;
    public FfiAudioPlacement Placement;

    public static FfiAudioPlayOptions From(in AudioPlayOptions options)
    {
        AudioGuards.RequirePlayOptions(options, nameof(options));

        var ffi = new FfiAudioPlayOptions();
        var flags = FfiAudioPlayOptionFlags.None;
        if (options.Listeners is { } listeners)
        {
            flags |= FfiAudioPlayOptionFlags.Listeners;
            ffi.ListenerMask = listeners.Mask;
            ffi.ListenerBlend = (byte)listeners.Blend;
        }
        if (options.TimeStretch is { } timeStretch)
        {
            flags |= FfiAudioPlayOptionFlags.TimeStretch;
            ffi.Tempo = timeStretch.Tempo;
            ffi.TransposeSemitones = timeStretch.TransposeSemitones;
            ffi.TimeStretchQuality = (byte)timeStretch.Quality;
        }
        if (options.UseClipMarkers == false)
            flags |= FfiAudioPlayOptionFlags.IgnoreClipMarkers;
        if (options.LoopRegion is { } loopRegion)
        {
            flags |= FfiAudioPlayOptionFlags.LoopRegion;
            ffi.LoopStart = loopRegion.Start;
            ffi.LoopEnd = loopRegion.End;
        }
        if (options.Spatializer is not null)
            flags |= FfiAudioPlayOptionFlags.Spatializer;

        if (options.Bus is { } bus)
        {
            flags |= FfiAudioPlayOptionFlags.Bus;
            ffi.BusId = bus.Value;
        }

        if (options.Volume is { } volume)
        {
            flags |= FfiAudioPlayOptionFlags.Volume;
            ffi.Volume = volume;
        }

        if (options.PlaybackRate is { } playbackRate)
        {
            flags |= FfiAudioPlayOptionFlags.PlaybackRate;
            ffi.PlaybackRate = playbackRate;
        }

        if (options.Pan is { } pan)
        {
            flags |= FfiAudioPlayOptionFlags.Pan;
            ffi.Pan = pan;
        }

        if (options.StartTime is { } startTime)
        {
            flags |= FfiAudioPlayOptionFlags.StartTime;
            ffi.StartTime = startTime;
        }

        if (options.Looping is { } looping)
        {
            flags |= FfiAudioPlayOptionFlags.Looping;
            ffi.Looping = looping ? (byte)1 : (byte)0;
        }

        if (options.Priority is { } priority)
        {
            flags |= FfiAudioPlayOptionFlags.Priority;
            ffi.Priority = priority;
        }

        if (options.FadeIn is { } fadeIn)
        {
            flags |= FfiAudioPlayOptionFlags.FadeIn;
            ffi.FadeInSeconds = fadeIn.Seconds;
            ffi.FadeInShape = (byte)fadeIn.Shape;
        }

        if (options.Attenuation is { } attenuation)
        {
            attenuation = AudioGuards.RequireAttenuation(attenuation, nameof(options));
            flags |= FfiAudioPlayOptionFlags.Attenuation;
            ffi.AttenuationMinDistance = attenuation.MinDistance;
            ffi.AttenuationMaxDistance = attenuation.MaxDistance;
            ffi.AttenuationMode = (byte)attenuation.Mode;
        }

        if (options.Cone is { } cone)
        {
            flags |= FfiAudioPlayOptionFlags.Cone;
            ffi.ConeInnerAngle = cone.InnerAngle;
            ffi.ConeOuterAngle = cone.OuterAngle;
            ffi.ConeOuterGain = cone.OuterGain;
            ffi.ConeForwardX = cone.Forward.X;
            ffi.ConeForwardY = cone.Forward.Y;
            ffi.ConeForwardZ = cone.Forward.Z;
        }
        if (options.Occlusion is { } occlusion)
        {
            flags |= FfiAudioPlayOptionFlags.Occlusion;
            ffi.Occlusion = occlusion.Occlusion;
            ffi.Obstruction = occlusion.Obstruction;
        }
        if (options.Placement is { } placement)
        {
            AudioGuards.RequirePlacement(placement, nameof(options));
            flags |= FfiAudioPlayOptionFlags.Placement;
            ffi.Placement = placement.ToFfi();
        }
        AudioScheduledTime? at = options.StartAt;
        if (options.Quantize is { } grid && grid != Quantization.None)
            throw new InvalidOperationException("Quantized playback requires an AudioPlayScope to own its schedule.");
        if (at is { } time)
        {
            var (kind, value) = time.Native;
            flags |= FfiAudioPlayOptionFlags.StartSample;
            if (kind == 1) flags |= FfiAudioPlayOptionFlags.MusicalStart;
            ffi.StartSample = value;
        }
        ffi.Flags = (uint)flags;
        return ffi;
    }
}
