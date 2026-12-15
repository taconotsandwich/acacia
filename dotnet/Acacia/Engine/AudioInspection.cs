using System.Text.Json;

namespace Acacia.Engine;

/// <summary>An owned control-thread snapshot. Meter and playhead observations are not sample-atomic.</summary>
public sealed class AudioInspection
{
    public const int MaxBytes = 16 * 1024 * 1024;
    private readonly byte[] _json;
    public ulong DspSample { get; }
    public uint SampleRate { get; }
    public bool Paused { get; }
    public float MasterVolume { get; }
    public ulong OutputLatencyFrames { get; }
    public AudioDiagnostics Diagnostics { get; }
    public AudioSampleMemory SampleMemory { get; }
    public IReadOnlyList<AudioBankInspection> Banks { get; }
    public IReadOnlyList<AudioBankAssetInspection> BankAssets { get; }
    public IReadOnlyList<AudioListenerInspection> Listeners { get; }
    public IReadOnlyList<AudioVoiceInspection> Voices { get; }
    public IReadOnlyList<AudioBusInspection> Buses { get; }
    public IReadOnlyList<AudioVcaInspection> Vcas { get; }
    public AudioEventsInspection? Events { get; }
    public AudioBeatInspection? Beat { get; }
    public AudioInputInspection? Input { get; }
    public AudioProcessorsInspection? Processors { get; }

    private AudioInspection(byte[] json)
    {
        using var document = JsonDocument.Parse(json);
        var root = document.RootElement;
        _json = json;
        DspSample = root.GetProperty("dsp_sample").GetUInt64();
        SampleRate = root.GetProperty("sample_rate").GetUInt32();
        Paused = root.GetProperty("paused").GetBoolean();
        MasterVolume = root.GetProperty("master_volume").GetSingle();
        OutputLatencyFrames = root.GetProperty("output_latency_frames").GetUInt64();
        Diagnostics = AudioInspectionReader.Read<AudioDiagnostics>(root.GetProperty("diagnostics"));
        SampleMemory = AudioInspectionReader.Read<AudioSampleMemory>(root.GetProperty("sample_memory"));
        Banks = AudioInspectionReader.List(root, "banks", AudioInspectionReader.Read<AudioBankInspection>);
        BankAssets = AudioInspectionReader.List(root, "bank_assets", AudioInspectionReader.BankAsset);
        Listeners = AudioInspectionReader.List(root, "listeners", AudioInspectionReader.Listener);
        Voices = AudioInspectionReader.List(root, "voices", AudioInspectionReader.Voice);
        Buses = AudioInspectionReader.List(root, "buses", AudioInspectionReader.Bus);
        Vcas = AudioInspectionReader.List(root, "vcas", AudioInspectionReader.Read<AudioVcaInspection>);
        Events = root.GetProperty("events").ValueKind == JsonValueKind.Null ? null
            : AudioInspectionReader.Events(root.GetProperty("events"));
        Beat = root.GetProperty("beat").ValueKind == JsonValueKind.Null ? null
            : AudioInspectionReader.Beat(root.GetProperty("beat"));
        Input = root.GetProperty("input").ValueKind == JsonValueKind.Null ? null
            : AudioInspectionReader.Input(root.GetProperty("input"));
        Processors = root.GetProperty("processors").ValueKind == JsonValueKind.Null ? null
            : AudioInspectionReader.Processors(root.GetProperty("processors"));
    }

    public static AudioInspection FromJson(ReadOnlySpan<byte> json)
    {
        if (json.Length == 0 || json.Length > MaxBytes)
            throw new ArgumentOutOfRangeException(nameof(json));
        return new(json.ToArray());
    }

    /// <summary>Return the captured UTF-8 JSON, retaining all uint64 precision.</summary>
    public byte[] ToJson() => (byte[])_json.Clone();

    public static unsafe AudioInspection Capture()
    {
        ulong handle;
        AudioInterop.Check(NativeMethods.acacia_audio_inspection_capture((IntPtr)(&handle)), "Audio inspection capture failed");
        return new(ReadHandleAndRelease(handle));
    }

    /// <summary>Apply one live edit to the active runtime through the `"acacia.audio"` inspection provider.</summary>
    public static unsafe AudioEffect? Apply(AudioLiveEdit edit)
    {
        byte[] request = AudioLiveCodec.WriteEdit(edit);
        ulong handle;
        fixed (byte* data = request)
            AudioInterop.Check(
                NativeMethods.acacia_audio_inspection_command((IntPtr)data, (uint)request.Length, (IntPtr)(&handle)),
                "Audio inspection command failed");
        return AudioLiveCodec.ReadEditResult(ReadHandleAndRelease(handle));
    }

    private static unsafe byte[] ReadHandleAndRelease(ulong handle)
    {
        try
        {
            int length = NativeMethods.acacia_audio_inspection_read(handle, IntPtr.Zero, 0);
            if (length <= 0 || length > MaxBytes)
                throw new InvalidOperationException(NativeErrors.Describe("Audio inspection length is invalid"));
            byte[] bytes = new byte[length];
            fixed (byte* data = bytes)
                if (NativeMethods.acacia_audio_inspection_read(handle, (IntPtr)data, (uint)length) != length)
                    throw new InvalidOperationException(NativeErrors.Describe("Audio inspection read failed"));
            return bytes;
        }
        finally
        {
            AudioInterop.Check(NativeMethods.acacia_audio_inspection_release(handle), "Audio inspection release failed");
        }
    }
}

public sealed record AudioBankInspection(ulong Id, string Name, bool Pinned, int AssetCount, uint ResidencyLeases, bool Unloading);
public sealed record AudioBankAssetInspection(ulong Bank, AssetId Id, string Name, AudioBankAssetKind Kind, string Reference);
public sealed record AudioInputInspection(AudioInputPermission Permission, string? Error, IReadOnlyList<AudioInputSessionInspection> Sessions);
public sealed record AudioInputSessionInspection(
    ulong Id, bool Capturing, bool Suspended, AudioInputFormat? Format, ulong AvailableFrames, AudioInputPosition Position,
    AudioInputDiagnostics Diagnostics, AudioInputProcessingStatus? Processing, AudioVoiceId? MonitorVoice,
    AudioInputDriftStatus? MonitorDrift, string? Error);
public sealed record AudioProcessorsInspection(IReadOnlyList<AudioProcessorInspection> Factories, IReadOnlyList<AudioPluginInspection> Plugins);
public sealed record AudioProcessorInspection(
    ulong Id, string Name, AudioProcessorKind Kind, ulong LiveInstances, ulong FaultCount,
    IReadOnlyList<AudioEffectParameterInfo> Parameters);
public sealed record AudioPluginInspection(ulong Id, string Name, string Path, IReadOnlyList<ulong> Processors);
public sealed record AudioVcaInspection(uint Id, string Name, float Volume);
public sealed record AudioListenerInspection(int Index, AudioListener Listener);
public sealed record AudioVoiceInspection(
    AudioVoiceId Id, uint Bus, float Volume, float PlaybackRate, float Pan, byte Priority,
    AudioVoiceStatus Status, bool Looping, AudioLoopRegion? LoopRegion,
    AudioListenerSelection Listeners, IReadOnlyList<AudioVoiceSend> Sends,
    IReadOnlyList<AudioEffectInspection> Effects, IReadOnlyList<AudioGraphInterfacePin>? GraphInputs, ulong? GraphId);
public sealed record AudioBusInspection(
    uint Id, string Path, uint? Parent, uint? Vca, float Volume, bool Muted, bool Soloed, bool Paused,
    AudioMeterInspection Meter, AudioBusCpuCost Cost, IReadOnlyList<AudioVoiceSend> Sends,
    IReadOnlyList<AudioEffectInspection> Effects);
public sealed record AudioMeterInspection(uint Channels, IReadOnlyList<float> Peak, IReadOnlyList<float> Rms);
public sealed record AudioEffectInspection(
    AudioEffect Handle, AudioEffectKind Kind, bool Bypass, AudioEffectLoadState LoadState,
    string? LoadError, ulong LatencyFrames, AudioCpuCost Cost,
    IReadOnlyList<AudioEffectParameterInspection> Parameters, AudioBusId? Sidechain);
public sealed record AudioEffectParameterInspection(
    AudioEffectParameterInfo Descriptor, AudioEffectParameterValue Value);

public abstract record AudioEffectParameterValue
{
    private AudioEffectParameterValue() { }

    public static implicit operator AudioEffectParameterValue(float value) => new Float(value);
    public static implicit operator AudioEffectParameterValue(int value) => new Integer(value);
    public static implicit operator AudioEffectParameterValue(bool value) => new Boolean(value);

    public sealed record Float(float Value) : AudioEffectParameterValue;
    public sealed record Integer(int Value) : AudioEffectParameterValue;
    public sealed record Boolean(bool Value) : AudioEffectParameterValue;
    public sealed record Data(ReadOnlyMemory<byte> Value) : AudioEffectParameterValue;
}

public sealed record AudioEventsInspection(
    IReadOnlyList<AudioEventInspection> Instances, IReadOnlyList<AudioEventParameterInspection> Globals);
public sealed record AudioEventInspection(
    uint Id, string Name, string? AssetReference, uint? Parent, string Bus, EventState State,
    float Volume, float PlaybackRate, bool Paused, bool Released, double TimelinePosition,
    IReadOnlyList<AudioVoiceId> Voices, IReadOnlyList<AudioVoiceId> RetiringVoices,
    IReadOnlyList<AudioEventParameterInspection> Parameters,
    IReadOnlyList<AudioBuiltinParameterInspection> Builtins, string? Error);
public sealed record AudioBuiltinParameterInspection(string Name, float Value);
public sealed record AudioEventParameterInspection(AudioEventParameterInfo Definition, float Value);

[Flags]
public enum AudioEventParameterFlags : byte { Global = 1, ReadOnly = 2, Velocity = 4, HoldOnStop = 8 }

public abstract record AudioEventParameterInfo(string Name, AudioEventParameterFlags Flags)
{
    public sealed record Continuous(string Name, AudioEventParameterFlags Flags, float Min, float Max, float Default) : AudioEventParameterInfo(Name, Flags);
    public sealed record Discrete(string Name, AudioEventParameterFlags Flags, int Min, int Max, int Default) : AudioEventParameterInfo(Name, Flags);
    public sealed record Labeled(string Name, AudioEventParameterFlags Flags, IReadOnlyList<string> Labels, uint Default) : AudioEventParameterInfo(Name, Flags);
}

public sealed record AudioBeatInspection(
    double Bpm, double Beat, byte Numerator, byte Denominator, ushort TicksPerQuarterNote,
    ulong OriginSample, IReadOnlyList<AudioTempoSegmentInspection> TempoMap);
public sealed record AudioTempoSegmentInspection(double StartBeat, double Bpm);
