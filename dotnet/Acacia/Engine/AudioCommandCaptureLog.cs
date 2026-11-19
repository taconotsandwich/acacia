using System.Text.Json;

namespace Acacia.Engine;

public enum AudioCheckpointStatus { Pending, Ready, Unavailable, CapacityExceeded, Discarded }

public sealed record AudioCommandCaptureStatus
{
    public AudioCheckpointStatus Checkpoint { get; init; }
    public ulong CheckpointBytes { get; init; }
    public ulong InputBytes { get; init; }
    public ulong MissedInputObservations { get; init; }
    public bool PendingInputObservations { get; init; }
    public bool Recording { get; init; }
    public ulong AcceptedCommands { get; init; }
    public ulong MissedCommands { get; init; }
    public ulong AcceptedGraphInputs { get; init; }
    public ulong MissedGraphInputs { get; init; }
    public ulong QueuedGraphInputs { get; init; }
    public ulong AppliedGraphInputs { get; init; }
    public ulong DiscardedGraphInputs { get; init; }
    public ulong PayloadBytes { get; init; }
    public ulong Queued { get; init; }
    public ulong Dispatched { get; init; }
    public ulong Rejected { get; init; }
    public ulong Discarded { get; init; }
    public ulong Unavailable { get; init; }
    public bool RuntimeChanged { get; init; }
    public ulong PendingRenderBlocks { get; init; }
    public ulong MissedRenderBlocks { get; init; }

    internal static AudioCommandCaptureStatus Read(JsonElement value) => new()
    {
        Checkpoint = value.GetProperty("checkpoint").GetString() switch
        {
            "pending" => AudioCheckpointStatus.Pending,
            "ready" => AudioCheckpointStatus.Ready,
            "unavailable" => AudioCheckpointStatus.Unavailable,
            "capacity_exceeded" => AudioCheckpointStatus.CapacityExceeded,
            "discarded" => AudioCheckpointStatus.Discarded,
            _ => throw new JsonException("Unknown command checkpoint status."),
        },
        CheckpointBytes = value.GetProperty("checkpoint_bytes").GetUInt64(),
        InputBytes = value.GetProperty("input_bytes").GetUInt64(),
        MissedInputObservations = value.GetProperty("missed_input_observations").GetUInt64(),
        PendingInputObservations = value.GetProperty("pending_input_observations").GetBoolean(),
        Recording = value.GetProperty("recording").GetBoolean(),
        AcceptedCommands = value.GetProperty("accepted_commands").GetUInt64(),
        MissedCommands = value.GetProperty("missed_commands").GetUInt64(),
        AcceptedGraphInputs = value.GetProperty("accepted_graph_inputs").GetUInt64(),
        MissedGraphInputs = value.GetProperty("missed_graph_inputs").GetUInt64(),
        QueuedGraphInputs = value.GetProperty("queued_graph_inputs").GetUInt64(),
        AppliedGraphInputs = value.GetProperty("applied_graph_inputs").GetUInt64(),
        DiscardedGraphInputs = value.GetProperty("discarded_graph_inputs").GetUInt64(),
        PayloadBytes = value.GetProperty("payload_bytes").GetUInt64(),
        Queued = value.GetProperty("queued").GetUInt64(),
        Dispatched = value.GetProperty("dispatched").GetUInt64(),
        Rejected = value.GetProperty("rejected").GetUInt64(),
        Discarded = value.GetProperty("discarded").GetUInt64(),
        Unavailable = value.GetProperty("unavailable").GetUInt64(),
        RuntimeChanged = value.GetProperty("runtime_changed").GetBoolean(),
        PendingRenderBlocks = value.GetProperty("pending_render_blocks").GetUInt64(),
        MissedRenderBlocks = value.GetProperty("missed_render_blocks").GetUInt64(),
    };
}

public sealed class AudioCommandCaptureLog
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
        if (value.ValueKind != JsonValueKind.Array) throw new JsonException($"{name} must be an array.");
        return value;
    }

    public static AudioCommandCaptureLog FromJson(ReadOnlySpan<byte> json) => new(json.ToArray());
    internal static AudioCommandCaptureLog FromOwnedJson(byte[] json) => new(json);
    public byte[] ToJson() => (byte[])_json.Clone();
    internal ReadOnlySpan<byte> Json => _json;
}
