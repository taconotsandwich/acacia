using System.Numerics;
using System.Runtime.InteropServices;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine;

public readonly record struct AudioSourceGraphOptions
{
    public AudioSourceGraphOptions() { }
    /// <summary>Seconds rendered after completion or key-off, including feedback and effect tails; 0..600.</summary>
    public float TailSeconds { get; init; } = 2;
    /// <summary>Bound on queued and future controls per voice; 1..4096. Full queues reject writes.</summary>
    public uint ControlCapacity { get; init; } = 256;
    internal void Validate()
    {
        if (!float.IsFinite(TailSeconds) || TailSeconds is < 0 or > 600) throw new ArgumentOutOfRangeException(nameof(TailSeconds));
        if (ControlCapacity is < 1 or > 4096) throw new ArgumentOutOfRangeException(nameof(ControlCapacity));
    }
}

/// <summary>Immutable prepared program. Every play owns independent mutable DSP. Disposing the program does not stop existing voices.</summary>
public sealed class AudioSourceGraph : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;
    public uint SampleRate { get; }
    public AudioSourceGraphOptions Options { get; }
    public AudioGraphLayout Layout { get; }
    internal AudioSourceGraph(ulong handle, uint rate, AudioSourceGraphOptions options, AudioGraphLayout layout)
    { _handle = handle; SampleRate = rate; Options = options; Layout = layout; }
    internal ulong Handle { get { ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this); return _handle; } }
    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) == 0)
            AudioInterop.Check(NativeMethods.acacia_audio_source_graph_release(_handle), "Source graph release failed");
    }
}

public sealed partial class AudioSourceGraphDefinition
{
    /// <summary>Resolve assets and compile off the audio thread. Requires an audio output; an optional finished trigger begins the configured tail.</summary>
    public unsafe AudioSourceGraph Prepare(AudioMemory memory, uint sampleRate, AudioSourceGraphOptions? options = null, IReadOnlyDictionary<string, AudioClipAsset>? clips = null)
    {
        ArgumentNullException.ThrowIfNull(memory);
        ulong owner = memory.RequireHandle();
        ArgumentOutOfRangeException.ThrowIfZero(sampleRate);
        var limits = options ?? new AudioSourceGraphOptions();
        limits.Validate();
        byte[] bytes = ToRuntimeBytes();
        var layout = ValidateBytes(bytes, sampleRate, clips);
        using var scope = new AudioGraphClipScope(clips);
        ulong handle;
        fixed (byte* data = bytes)
        fixed (FfiAudioGraphClip* bindings = scope.Bindings)
            AudioInterop.Check(NativeMethods.acacia_audio_source_graph_prepare(owner, (IntPtr)data, (uint)bytes.Length, sampleRate,
                limits.TailSeconds, limits.ControlCapacity, (IntPtr)bindings, (uint)scope.Bindings.Length, (IntPtr)(&handle)), "Source graph preparation failed");
        GC.KeepAlive(clips);
        GC.KeepAlive(memory);
        return new AudioSourceGraph(handle, sampleRate, limits, layout);
    }
}

internal sealed class AudioGraphClipScope : IDisposable
{
    private readonly List<PinnedHandle> _pins = new();
    internal FfiAudioGraphClip[] Bindings { get; }
    internal AudioGraphClipScope(IReadOnlyDictionary<string, AudioClipAsset>? clips)
    {
        Bindings = new FfiAudioGraphClip[clips?.Count ?? 0];
        try {
            int index = 0;
            if (clips is not null) foreach (var (key, clip) in clips) {
                ArgumentNullException.ThrowIfNull(clip);
                byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(key);
                var pin = PinnedHandle.Alloc(utf8, GCHandleType.Pinned);
                _pins.Add(pin);
                Bindings[index++] = new() { Key = pin.AddrOfPinnedObject(), KeyLength = (uint)utf8.Length, Handle = clip.Handle };
            }
        } catch { Dispose(); throw; }
    }
    public void Dispose() { foreach (var pin in _pins) pin.Free(); _pins.Clear(); }
}

public static partial class Audio
{
    public static AudioVoice Play(AudioSourceGraph graph, in AudioPlayOptions options = default) => StartGraph(graph, options, 0, default, null);
    public static AudioVoice PlayAt2D(AudioSourceGraph graph, Vector2 position, in AudioPlayOptions options = default)
    { RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position)); return StartGraph(graph, options, 2, new Vector3(position, 0), null); }
    public static AudioVoice PlayAt3D(AudioSourceGraph graph, Vector3 position, in AudioPlayOptions options = default)
    { RuntimeReferenceGuards.RequireFiniteComponents(position, nameof(position)); return StartGraph(graph, options, 3, position, null); }
    public static AudioVoice PlayAttached2D(AudioSourceGraph graph, EntityRef entity, in AudioPlayOptions options = default) => StartGraph(graph, options, 2, default, entity);
    public static AudioVoice PlayAttached3D(AudioSourceGraph graph, EntityRef entity, in AudioPlayOptions options = default) => StartGraph(graph, options, 3, default, entity);

    private static unsafe AudioVoice StartGraph(AudioSourceGraph graph, in AudioPlayOptions options, byte dimension, Vector3 position, EntityRef? attached)
    {
        ArgumentNullException.ThrowIfNull(graph);
        AudioGuards.RequirePlayOptions(options, nameof(options));
        if (options.StartTime is { } start && start != 0 || options.Loop == true || options.LoopRegion.HasValue)
            throw new ArgumentException("Source graph playback does not support clip seek or loop options.", nameof(options));
        using var scope = new AudioPlayScope(options);
        FfiAudioPlayOptions playback = scope.Value;
        ulong handle = graph.Handle;
        uint voice;
        StatusCode status = attached is { } entity
            ? NativeMethods.acacia_audio_play_source_graph_attached(handle, (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, entity.Inner, dimension, (IntPtr)(&voice))
            : dimension != 0
                ? NativeMethods.acacia_audio_play_source_graph_at(handle, (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, dimension, position.X, position.Y, position.Z, (IntPtr)(&voice))
                : NativeMethods.acacia_audio_play_source_graph(handle, (IntPtr)(&playback), scope.SpatializerName, scope.SpatializerLength, scope.Preset, scope.MarkerPositions, scope.MarkerCount, scope.Concurrency, scope.MixMatrix, scope.Ambisonic, scope.AttenuationCurve, scope.AttenuationCurveCount, (IntPtr)(&voice));
        GC.KeepAlive(graph);
        AudioInterop.Check(status, "Source graph playback failed");
        return new AudioVoice(voice);
    }
}

public enum AudioGraphReplacementState { Idle, Pending, Active, Complete, Rejected }

public readonly partial struct AudioVoice
{
    /// <summary>Crossfade a prepared graph on this voice. Both graphs need resources until the old tail finishes.</summary>
    public void ReplaceGraph(AudioSourceGraph graph, ulong dspSample = 0, AudioFade fade = default)
    {
        ArgumentNullException.ThrowIfNull(graph);
        AudioGuards.RequireNonNegative(fade.Seconds, nameof(fade));
        EnumGuards.ThrowIfUndefined(fade.Shape, nameof(fade));
        StatusCode status = NativeMethods.acacia_audio_graph_replace(Id.NativeValue, graph.Handle, dspSample, fade.Seconds, (byte)fade.Shape);
        GC.KeepAlive(graph);
        AudioInterop.Check(status, "Source graph replacement failed");
    }

    public unsafe AudioGraphReplacementState GraphReplacementState
    {
        get
        {
            uint value;
            AudioInterop.Check(NativeMethods.acacia_audio_graph_replacement_state(Id.NativeValue, (IntPtr)(&value)), "Source graph replacement state unavailable");
            return (AudioGraphReplacementState)value;
        }
    }

    /// <summary>Set a typed input at a DSP sample. Overdue values apply on the next rendered sample, including after voice resume.</summary>
    public unsafe void SetGraphValue(string name, AudioGraphValue value, ulong dspSample)
    {
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* key = utf8) {
            IntPtr data = (IntPtr)key;
            StatusCode status = value.Kind switch {
                AudioGraphSignalKind.Float => NativeMethods.acacia_audio_graph_set_float(Id.NativeValue, data, (uint)utf8.Length, value.Float, dspSample),
                AudioGraphSignalKind.Integer => NativeMethods.acacia_audio_graph_set_integer(Id.NativeValue, data, (uint)utf8.Length, value.Integer, dspSample),
                AudioGraphSignalKind.Boolean => NativeMethods.acacia_audio_graph_set_boolean(Id.NativeValue, data, (uint)utf8.Length, (byte)(value.Boolean ? 1 : 0), dspSample),
                _ => throw new ArgumentException("Use TriggerGraph for trigger inputs.", nameof(value)),
            };
            AudioInterop.Check(status, "Graph value change failed");
        }
    }
    /// <summary>Pulse an input at a DSP sample. Same-input pulses on the same rendered sample coalesce.</summary>
    public unsafe void TriggerGraph(string name, ulong dspSample)
    {
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        fixed (byte* key = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_graph_trigger(Id.NativeValue, (IntPtr)key, (uint)utf8.Length, dspSample), "Graph trigger failed");
    }
}
