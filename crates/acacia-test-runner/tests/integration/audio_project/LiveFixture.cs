using Acacia.Engine;
using Acacia.Testing;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine.Audio;
using Acacia.Engine.Input;

internal sealed class LiveFixture
{
    public string Output { get; } = Required("ACACIA_AUDIO_LIVE_OUTPUT");
    public string Input { get; } = Required("ACACIA_AUDIO_LIVE_INPUT");
    public AudioBackend Backend { get; }
    private readonly string socketPath = Required("ACACIA_AUDIO_TEST_CONTROL");

    public LiveFixture()
    {
        string backend = Output.Split(':', 2)[0];
        Expect.IsTrue(Input.StartsWith(backend + ":", StringComparison.Ordinal));
        Backend = backend switch {
            "jack" => AudioBackend.Jack,
            "pipewire" => AudioBackend.PipeWire,
            "pulseaudio" => AudioBackend.PulseAudio,
            _ => throw new InvalidOperationException("Live DC probes require a private virtual server"),
        };
    }

    public JsonElement Control(string action, uint? rate = null, bool crash = false)
    {
        using var request = new MemoryStream();
        using (var writer = new Utf8JsonWriter(request)) {
            writer.WriteStartObject();
            writer.WriteString("action", action);
            writer.WriteNumber("pid", Environment.ProcessId);
            if (rate is { } value) writer.WriteNumber("rate", value);
            if (crash) writer.WriteBoolean("crash", true);
            writer.WriteEndObject();
        }
        using var socket = new Socket(AddressFamily.Unix, SocketType.Stream, ProtocolType.Unspecified) {
            SendTimeout = 15_000, ReceiveTimeout = 15_000,
        };
        socket.Connect(new UnixDomainSocketEndPoint(socketPath));
        using var stream = new NetworkStream(socket);
        stream.Write(request.ToArray());
        stream.WriteByte((byte)'\n');
        using var response = new MemoryStream();
        while (true) {
            int value = stream.ReadByte();
            if (value == '\n') break;
            if (value < 0 || response.Length == 65_536)
                throw new InvalidOperationException("Truncated or oversized audio fixture response");
            response.WriteByte((byte)value);
        }
        using JsonDocument document = JsonDocument.Parse(response.ToArray());
        Expect.IsTrue(document.RootElement.GetProperty("ok").GetBoolean(), document.RootElement.ToString());
        return document.RootElement.Clone();
    }

    public (bool Released, JsonElement State) Released()
    {
        JsonElement state = Control("inspect");
        string[] keys = Backend switch {
            AudioBackend.Jack => ["ports"],
            AudioBackend.PipeWire => ["nodes"],
            AudioBackend.PulseAudio => ["clients", "outputs", "inputs"],
            _ => throw new InvalidOperationException("Unsupported private server"),
        };
        return (keys.All(key => state.GetProperty(key).GetArrayLength() == 0), state);
    }

    public void Observe(TestContext test, AudioInputSession capture, string phase)
    {
        AudioOutputFormat output = Audio.OutputFormat ?? throw new InvalidOperationException("Missing output");
        AudioInputFormat input = capture.Format ?? throw new InvalidOperationException("Missing input");
        Expect.Equal(Backend, output.Backend);
        Expect.Equal((ushort)2, output.Channels);
        Expect.Equal(48_000u, input.SampleRate);
        Expect.Equal((ushort)2, input.Channels);
        test.Observe("environment", new Dictionary<string, object?> {
            ["phase"] = phase, ["os"] = RuntimeInformation.OSDescription,
            ["arch"] = RuntimeInformation.ProcessArchitecture.ToString(), ["language"] = "csharp",
            ["backend"] = Output.Split(':', 2)[0],
            ["requested"] = new Dictionary<string, object?> {
                ["output"] = Output, ["input"] = Input, ["sample_rate"] = 48_000,
                ["channels"] = 2, ["buffer_size"] = 256,
            },
            ["effective"] = new Dictionary<string, object?> {
                ["mode"] = Audio.OutputMode == AudioOutputMode.Realtime ? "realtime" : "manual",
                ["output"] = JsonSerializer.SerializeToElement(output, LiveEvidenceJson.Default.AudioOutputFormat),
                ["input"] = JsonSerializer.SerializeToElement(input, LiveEvidenceJson.Default.AudioInputFormat),
            },
            ["hardware_coverage"] = "untested", ["hardware_reason"] = "private virtual server",
        });
        test.Observe("input_diagnostics", capture.Diagnostics, LiveEvidenceJson.Default.AudioInputDiagnostics);
        test.Observe("diagnostics", Audio.Diagnostics, AudioEvidenceJson.Default.AudioDiagnostics);
    }

    private static string Required(string name) => Environment.GetEnvironmentVariable(name)
        ?? throw new InvalidOperationException($"Missing private audio fixture setting {name}");
}

internal sealed class LiveInputProbe(AudioInputSession capture)
{
    private readonly ulong after = capture.Position.Captured;
    private readonly AudioInputFormat format = capture.Format ?? throw new InvalidOperationException("Missing capture format");
    private readonly float[] pcm = new float[2048];
    private AudioPcmRead? first;
    private AudioPcmRead? last;
    private int matching;
    private int frames;
    private int blocks;
    private int dspEstimateCorrections;
    private ulong maximumDspEstimateCorrection;

    public bool Drain()
    {
        int pending = capture.AvailableFrames;
        int drained = 0;
        while (drained < pending) {
            AudioPcmRead read = capture.Read(pcm);
            if (read.Frames == 0) break;
            Expect.Equal(48_000u, read.DspSampleRate);
            if (last is { } previous) {
                ulong sourceFrames = (ulong)previous.Frames * format.CaptureSampleRate / format.SampleRate;
                Expect.IsTrue(read.SourceFrame >= previous.SourceFrame + sourceFrames);
                // Capture DSP positions are callback-relative estimates. A new
                // input block can correct the preceding block's extrapolation.
                if (read.DspSample < previous.DspSample) {
                    dspEstimateCorrections++;
                    maximumDspEstimateCorrection = Math.Max(maximumDspEstimateCorrection,
                        previous.DspSample - read.DspSample);
                }
                Expect.IsTrue(read.HostTimeNanos >= previous.HostTimeNanos,
                    $"Capture host time regressed: previous={previous}; current={read}");
            }
            first ??= read;
            last = read;
            frames += read.Frames;
            blocks++;
            drained += read.Frames;
            for (int frame = 0; frame < read.Frames; frame++) {
                ulong sourceOffset = (ulong)frame * format.CaptureSampleRate / format.SampleRate;
                if (read.SourceFrame + sourceOffset < after) continue;
                float left = pcm[frame * 2], right = pcm[frame * 2 + 1];
                Expect.IsTrue(float.IsFinite(left) && float.IsFinite(right));
                matching = Math.Abs(left - 0.125f) < 0.001f && Math.Abs(right + 0.25f) < 0.001f
                    ? matching + 1 : 0;
            }
        }
        return matching >= 512;
    }

    public void Observe(TestContext test, string phase)
    {
        AudioPcmRead begin = first ?? throw new InvalidOperationException("No captured PCM");
        AudioPcmRead end = last!.Value;
        double drift = (double)end.DspSample - begin.DspSample
            - (double)(end.SourceFrame - begin.SourceFrame) * end.DspSampleRate / format.CaptureSampleRate;
        test.Observe("signal", new Dictionary<string, object?> {
            ["phase"] = phase, ["frames"] = frames, ["blocks"] = blocks, ["matching_frames"] = matching,
            ["capture_to_dsp_drift_frames"] = drift,
            ["dsp_estimate_corrections"] = dspEstimateCorrections,
            ["maximum_dsp_estimate_correction_frames"] = maximumDspEstimateCorrection,
            ["capture_sample_rate"] = format.CaptureSampleRate, ["read_sample_rate"] = format.SampleRate,
            ["first"] = JsonSerializer.SerializeToElement(begin, LiveEvidenceJson.Default.AudioPcmRead),
            ["last"] = JsonSerializer.SerializeToElement(end, LiveEvidenceJson.Default.AudioPcmRead),
        });
    }
}

[JsonSourceGenerationOptions(PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower)]
[JsonSerializable(typeof(AudioOutputFormat))]
[JsonSerializable(typeof(AudioInputFormat))]
[JsonSerializable(typeof(AudioInputDiagnostics))]
[JsonSerializable(typeof(AudioRecordingStatus))]
[JsonSerializable(typeof(AudioPcmRead))]
internal partial class LiveEvidenceJson : JsonSerializerContext;
