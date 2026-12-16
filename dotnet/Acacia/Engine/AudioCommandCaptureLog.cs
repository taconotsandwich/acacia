using System.Text.Json;

namespace Acacia.Engine;

internal sealed class AudioCommandCaptureLog
{
    private readonly byte[] _json;
    public uint SampleRate { get; }
    public ulong StartDspSample { get; }
    public ulong RuntimeGeneration { get; }
    public AudioCommandCaptureStatus Status { get; }
    public JsonElement Checkpoint { get; }
    public JsonElement Config { get; }
    public JsonElement Commands { get; }
    public JsonElement GraphInputs { get; }
    public JsonElement RenderBlocks { get; }
    public JsonElement AnalyzerObservations { get; }
    public JsonElement StreamObservations { get; }

    private AudioCommandCaptureLog(byte[] ownedJson)
    {
        _json = ownedJson;
        using var document = JsonDocument.Parse(_json, new JsonDocumentOptions { MaxDepth = 128 });
        var root = document.RootElement.Clone();
        SampleRate = root.GetProperty("sample_rate").GetUInt32();
        StartDspSample = root.GetProperty("start_dsp_sample").GetUInt64();
        RuntimeGeneration = root.GetProperty("runtime_generation").GetUInt64();
        Status = AudioCommandCaptureStatus.Read(root.GetProperty("status"));
        Checkpoint = root.GetProperty("checkpoint");
        Config = root.GetProperty("config");
        Commands = Array(root, "commands");
        GraphInputs = Array(root, "graph_inputs");
        RenderBlocks = Array(root, "render_blocks");
        AnalyzerObservations = Array(root, "analyzer_observations");
        StreamObservations = Array(root, "stream_observations");
    }

    private static JsonElement Array(JsonElement root, string name)
    {
        var value = root.GetProperty(name);
        if (value.ValueKind != JsonValueKind.Array)
            throw new JsonException($"{name} must be an array.");
        return value;
    }

    public static AudioCommandCaptureLog FromJson(ReadOnlySpan<byte> json) => new(json.ToArray());

    internal static AudioCommandCaptureLog FromOwnedJson(byte[] json) => new(json);

    public byte[] ToJson() => (byte[])_json.Clone();

    internal ReadOnlySpan<byte> Json => _json;
}
