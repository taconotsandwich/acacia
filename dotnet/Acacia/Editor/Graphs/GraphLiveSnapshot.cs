namespace Acacia.Editor.Graphs;

public sealed record GraphLiveSnapshot
{
    /// <summary>The play or remote session the snapshot was captured from, which is no graph session.</summary>
    public Guid Session { get; init; }

    public string Domain { get; init; } = string.Empty;

    public ulong Frame { get; init; }

    public IReadOnlyList<GraphLiveRecord> Records { get; init; } = Array.Empty<GraphLiveRecord>();
}
