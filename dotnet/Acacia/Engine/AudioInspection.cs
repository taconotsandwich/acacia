using System.Text.Json;
using Acacia.Engine.Audio;
using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>An owned control-thread snapshot. Meter and playhead observations are not sample-atomic.</summary>
internal sealed class AudioInspection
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
        Events =
            root.GetProperty("events").ValueKind == JsonValueKind.Null
                ? null
                : AudioInspectionReader.Events(root.GetProperty("events"));
        Beat =
            root.GetProperty("beat").ValueKind == JsonValueKind.Null
                ? null
                : AudioInspectionReader.Beat(root.GetProperty("beat"));
        Input =
            root.GetProperty("input").ValueKind == JsonValueKind.Null
                ? null
                : AudioInspectionReader.Input(root.GetProperty("input"));
        Processors =
            root.GetProperty("processors").ValueKind == JsonValueKind.Null
                ? null
                : AudioInspectionReader.Processors(root.GetProperty("processors"));
    }

    public static AudioInspection FromJson(ReadOnlySpan<byte> json)
    {
        AudioGuards.RequireParameter(
            json.Length is > 0 and <= MaxBytes,
            "inspection",
            "invalid inspection JSON or snapshot exceeds 16 MiB"
        );
        return new(json.ToArray());
    }

    /// <summary>Return the captured UTF-8 JSON, retaining all uint64 precision.</summary>
    public byte[] ToJson() => (byte[])_json.Clone();

    public static unsafe AudioInspection Capture()
    {
        ulong handle;
        AudioInterop.Check(
            NativeMethods.acacia_audio_inspection_capture((IntPtr)(&handle)),
            "Audio inspection capture failed"
        );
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
                "Audio inspection command failed"
            );
        return AudioLiveCodec.ReadEditResult(ReadHandleAndRelease(handle));
    }

    private static unsafe byte[] ReadHandleAndRelease(ulong handle)
    {
        try
        {
            int length = NativeMethods.acacia_audio_inspection_read(handle, IntPtr.Zero, 0);
            if (length <= 0 || length > MaxBytes)
                throw AudioException.Failure("Audio inspection length is invalid");
            byte[] bytes = new byte[length];
            fixed (byte* data = bytes)
                if (NativeMethods.acacia_audio_inspection_read(handle, (IntPtr)data, (uint)length) != length)
                    throw AudioException.Failure("Audio inspection read failed");
            return bytes;
        }
        finally
        {
            AudioInterop.Check(
                NativeMethods.acacia_audio_inspection_release(handle),
                "Audio inspection release failed"
            );
        }
    }
}
