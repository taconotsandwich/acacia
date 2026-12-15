using System.Runtime.InteropServices;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

public readonly record struct AudioConcurrencyOptions
{
    public IReadOnlyList<string>? Groups { get; init; }
    public ulong Owner { get; init; }
    /// <summary>Count toward group limits but exclude this playback from stealing candidates.</summary>
    public bool Protected { get; init; }

    internal byte[][] CopyNames()
    {
        string[] groups = Groups?.ToArray() ?? [];
        if (groups.Length > 8) throw new ArgumentOutOfRangeException(nameof(Groups));
        var unique = new HashSet<string>(StringComparer.Ordinal);
        var names = new byte[groups.Length][];
        for (int i = 0; i < groups.Length; i++)
        {
            names[i] = Audio.ConcurrencyName(groups[i]);
            if (!unique.Add(groups[i])) throw new ArgumentException("Duplicate concurrency group", nameof(Groups));
        }
        return names;
    }
}

internal sealed class AudioConcurrencyPins : IDisposable
{
    private readonly List<PinnedHandle> pins = [];
    internal IntPtr Pointer { get; private set; }

    internal AudioConcurrencyPins(AudioConcurrencyOptions? options)
    {
        if (options is not { } value) return;
        try
        {
            byte[][] names = value.CopyNames();
            var groups = new FfiAudioConcurrencyGroup[names.Length];
            for (int i = 0; i < names.Length; i++)
                groups[i] = new FfiAudioConcurrencyGroup { Name = Pin(names[i]), Length = (uint)names[i].Length };
            Pointer = Pin(new[] { new FfiAudioConcurrencyOptions {
                Groups = groups.Length == 0 ? IntPtr.Zero : Pin(groups),
                GroupCount = (uint)groups.Length, Owner = value.Owner,
                ProtectFromStealing = value.Protected ? (byte)1 : (byte)0,
            } });
        }
        catch
        {
            Dispose();
            throw;
        }
    }

    private IntPtr Pin<T>(T[] values) where T : struct
    {
        PinnedHandle handle = PinnedHandle.Alloc(values, GCHandleType.Pinned);
        pins.Add(handle);
        return handle.AddrOfPinnedObject();
    }

    public void Dispose()
    {
        foreach (PinnedHandle handle in pins) handle.Free();
        pins.Clear();
        Pointer = IntPtr.Zero;
    }
}

public enum AudioConcurrencyRule : byte
{
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}

public enum AudioDuckingMode : byte { Age, Distance, Priority }

public enum AudioConcurrencyDecisionKind : byte { Rejected, Stolen }
public enum AudioConcurrencyPlaybackKind : byte { Event, Voice }
public enum AudioConcurrencyScope : byte { Group, Event, Engine }
public enum AudioConcurrencyReason : byte
{
    CountLimit, RetriggerDelay, ProtectedMembers, Priority, Distance,
    UnknownGroup, EventLimit, HistoryCapacity, AdmissionCapacity,
}

public readonly record struct AudioConcurrencyPlayback(AudioConcurrencyPlaybackKind Kind, uint Id);

public readonly record struct AudioConcurrencyDecision(
    AudioConcurrencyDecisionKind Kind,
    AudioConcurrencyPlayback Playback,
    AudioConcurrencyPlayback? Replacement,
    ulong Owner,
    AudioConcurrencyScope Scope,
    string Name,
    AudioConcurrencyReason Reason,
    AudioConcurrencyRule? Rule,
    ulong DspSample,
    uint SampleRate)
{
    internal static AudioConcurrencyDecision DecodeEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        var reader = new ArenaSpanReader(payload);
        byte kind = reader.ReadU8();
        byte playbackKind = reader.ReadU8();
        byte replacementKind = reader.ReadU8();
        byte scope = reader.ReadU8();
        byte reason = reader.ReadU8();
        byte rule = reader.ReadU8();
        string name = reader.ReadString();
        uint sampleRate = evt.U320;
        uint playback = evt.U321;
        uint replacement = evt.U322;
        if (!EnumGuards.IsDefined((AudioConcurrencyDecisionKind)kind)
            || !EnumGuards.IsDefined((AudioConcurrencyPlaybackKind)playbackKind)
            || !EnumGuards.IsDefined((AudioConcurrencyScope)scope)
            || !EnumGuards.IsDefined((AudioConcurrencyReason)reason)
            || (rule != byte.MaxValue && !EnumGuards.IsDefined((AudioConcurrencyRule)rule))
            || sampleRate == 0)
            throw new InvalidOperationException("Invalid native concurrency decision.");
        bool stolen = kind == (byte)AudioConcurrencyDecisionKind.Stolen;
        if (stolen
            ? !EnumGuards.IsDefined((AudioConcurrencyPlaybackKind)replacementKind)
            : replacementKind != byte.MaxValue)
            throw new InvalidOperationException("Invalid native concurrency replacement.");
        return new(
            (AudioConcurrencyDecisionKind)kind,
            new((AudioConcurrencyPlaybackKind)playbackKind, playback),
            stolen ? new AudioConcurrencyPlayback((AudioConcurrencyPlaybackKind)replacementKind, replacement) : null,
            evt.SourceId,
            (AudioConcurrencyScope)scope,
            name,
            (AudioConcurrencyReason)reason,
            rule == byte.MaxValue ? null : (AudioConcurrencyRule)rule,
            evt.U64Aux,
            sampleRate);
    }
}

public readonly record struct AudioConcurrencyDiagnostics(ulong Rejected, ulong Stolen, ulong DroppedNotices);

public readonly record struct AudioConcurrencyDucking
{
    public float VolumeScale { get; init; } = 1;
    public AudioDuckingMode Mode { get; init; }
    public float AttackSeconds { get; init; }
    public float RecoverySeconds { get; init; }
    public bool CanRecover { get; init; } = true;

    public AudioConcurrencyDucking() { }

    internal void Validate()
    {
        AudioGuards.RequireNonNegative(VolumeScale, nameof(VolumeScale));
        if (VolumeScale > 1) throw new ArgumentOutOfRangeException(nameof(VolumeScale));
        if (!EnumGuards.IsDefined(Mode)) throw new ArgumentOutOfRangeException(nameof(Mode));
        AudioGuards.RequireNonNegative(AttackSeconds, nameof(AttackSeconds));
        AudioGuards.RequireNonNegative(RecoverySeconds, nameof(RecoverySeconds));
    }
}

public readonly record struct AudioConcurrencySettings
{
    public uint MaxCount { get; init; } = 1;
    public AudioConcurrencyRule Rule { get; init; }
    public bool LimitToOwner { get; init; }
    public float RetriggerSeconds { get; init; }
    public AudioFade StealFade { get; init; }
    public AudioConcurrencyDucking Ducking { get; init; } = new();

    public AudioConcurrencySettings() { }

    internal FfiAudioConcurrencySettings ToNative()
    {
        if (MaxCount is 0 or > 4096) throw new ArgumentOutOfRangeException(nameof(MaxCount));
        if (!EnumGuards.IsDefined(Rule)) throw new ArgumentOutOfRangeException(nameof(Rule));
        AudioGuards.RequireNonNegative(RetriggerSeconds, nameof(RetriggerSeconds));
        AudioGuards.RequireFade(StealFade, nameof(StealFade));
        Ducking.Validate();
        return new FfiAudioConcurrencySettings
        {
            MaxCount = MaxCount,
            Rule = (byte)Rule,
            LimitToOwner = LimitToOwner ? (byte)1 : (byte)0,
            RetriggerSeconds = RetriggerSeconds,
            StealFadeSeconds = StealFade.Seconds,
            StealFadeShape = (byte)StealFade.Shape,
            DuckVolumeScale = Ducking.VolumeScale,
            DuckAttackSeconds = Ducking.AttackSeconds,
            DuckRecoverySeconds = Ducking.RecoverySeconds,
            DuckMode = (byte)Ducking.Mode,
            DuckCanRecover = Ducking.CanRecover ? (byte)1 : (byte)0,
        };
    }

    internal static AudioConcurrencySettings FromNative(FfiAudioConcurrencySettings value) => new()
    {
        MaxCount = value.MaxCount,
        Rule = (AudioConcurrencyRule)value.Rule,
        LimitToOwner = value.LimitToOwner != 0,
        RetriggerSeconds = value.RetriggerSeconds,
        StealFade = new AudioFade { Seconds = value.StealFadeSeconds, Shape = (FadeShape)value.StealFadeShape },
        Ducking = new AudioConcurrencyDucking {
            VolumeScale = value.DuckVolumeScale,
            AttackSeconds = value.DuckAttackSeconds,
            RecoverySeconds = value.DuckRecoverySeconds,
            Mode = (AudioDuckingMode)value.DuckMode,
            CanRecover = value.DuckCanRecover != 0,
        },
    };
}

public static partial class Audio
{
    public static IDisposable OnConcurrencyDecision(Action<AudioConcurrencyDecision> callback) => AudioEventDispatcher.OnConcurrencyDecision(callback);

    public static unsafe AudioConcurrencyDiagnostics ConcurrencyDiagnostics
    {
        get
        {
            FfiAudioConcurrencyDiagnostics value;
            AudioInterop.Check(NativeMethods.acacia_audio_concurrency_get_diagnostics((IntPtr)(&value)), "Concurrency diagnostics read failed");
            return new(value.Rejected, value.Stolen, value.DroppedNotices);
        }
    }

    /// <summary>Configure a shared voice and event limit. Active groups cannot be changed. At most 64 groups and 4,096 pending owner cooldowns are supported.</summary>
    public static unsafe void ConfigureConcurrency(string name, AudioConcurrencySettings settings)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value = settings.ToNative();
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_concurrency_configure((IntPtr)data, bytes.Length, (IntPtr)(&value)), "Concurrency configuration failed");
    }

    public static unsafe AudioConcurrencySettings? GetConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value;
        fixed (byte* data = bytes)
        {
            int result = NativeMethods.acacia_audio_concurrency_get((IntPtr)data, bytes.Length, (IntPtr)(&value));
            if (result < 0) throw new InvalidOperationException(NativeErrors.Describe("Concurrency read failed"));
            return result == 0 ? null : AudioConcurrencySettings.FromNative(value);
        }
    }

    public static unsafe void RemoveConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_concurrency_remove((IntPtr)data, bytes.Length), "Concurrency removal failed");
    }

    internal static byte[] ConcurrencyName(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (bytes.Length > 256) throw new ArgumentOutOfRangeException(nameof(name));
        return bytes;
    }
}
