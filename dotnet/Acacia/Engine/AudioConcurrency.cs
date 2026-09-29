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
    internal static AudioConcurrencyDecision FromNative(FfiAudioConcurrencyDecision value, string name)
    {
        if (!Enum.IsDefined((AudioConcurrencyDecisionKind)value.Kind)
            || !Enum.IsDefined((AudioConcurrencyPlaybackKind)value.PlaybackKind)
            || !Enum.IsDefined((AudioConcurrencyScope)value.Scope)
            || !Enum.IsDefined((AudioConcurrencyReason)value.Reason)
            || value.Rule != byte.MaxValue && !Enum.IsDefined((AudioConcurrencyRule)value.Rule)
            || value.SampleRate == 0)
            throw new InvalidOperationException("Invalid native concurrency decision.");
        bool stolen = value.Kind == (byte)AudioConcurrencyDecisionKind.Stolen;
        if (stolen ? !Enum.IsDefined((AudioConcurrencyPlaybackKind)value.ReplacementKind) : value.ReplacementKind != byte.MaxValue)
            throw new InvalidOperationException("Invalid native concurrency replacement.");
        return new((AudioConcurrencyDecisionKind)value.Kind,
            new((AudioConcurrencyPlaybackKind)value.PlaybackKind, value.Playback),
            stolen ? new AudioConcurrencyPlayback((AudioConcurrencyPlaybackKind)value.ReplacementKind, value.Replacement) : null,
            value.Owner, (AudioConcurrencyScope)value.Scope, name, (AudioConcurrencyReason)value.Reason,
            value.Rule == byte.MaxValue ? null : (AudioConcurrencyRule)value.Rule, value.DspSample, value.SampleRate);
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
        if (!Enum.IsDefined(Mode)) throw new ArgumentOutOfRangeException(nameof(Mode));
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
        if (!Enum.IsDefined(Rule)) throw new ArgumentOutOfRangeException(nameof(Rule));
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

    internal static unsafe AudioConcurrencyDecision ReadConcurrencyDecision(uint index)
    {
        FfiAudioConcurrencyDecision value;
        AudioInterop.Check(NativeMethods.acacia_audio_concurrency_decision_get(index, (IntPtr)(&value)), "Concurrency decision read failed");
        string name = AudioInterop.ReadText(index, NativeMethods.acacia_audio_concurrency_decision_get_name);
        return AudioConcurrencyDecision.FromNative(value, name);
    }

    /// <summary>Configure a shared voice and event limit. Active groups cannot be changed. At most 64 groups and 4,096 pending owner cooldowns are supported.</summary>
    public static unsafe void ConfigureConcurrency(string name, AudioConcurrencySettings settings)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value = settings.ToNative();
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_configure_concurrency((IntPtr)data, bytes.Length, (IntPtr)(&value)), "Concurrency configuration failed");
    }

    public static unsafe AudioConcurrencySettings? GetConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        FfiAudioConcurrencySettings value;
        fixed (byte* data = bytes)
        {
            int result = NativeMethods.acacia_audio_get_concurrency((IntPtr)data, bytes.Length, (IntPtr)(&value));
            if (result < 0) throw new InvalidOperationException(NativeErrors.Describe("Concurrency read failed"));
            return result == 0 ? null : AudioConcurrencySettings.FromNative(value);
        }
    }

    public static unsafe void RemoveConcurrency(string name)
    {
        byte[] bytes = ConcurrencyName(name);
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_remove_concurrency((IntPtr)data, bytes.Length), "Concurrency removal failed");
    }

    internal static byte[] ConcurrencyName(string name)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (bytes.Length > 256) throw new ArgumentOutOfRangeException(nameof(name));
        return bytes;
    }
}
