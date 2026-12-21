namespace Acacia.Editor.Graphs;

public sealed record GraphLiveRecord
{
    public Guid Entity { get; init; }

    public GraphLiveRevision? GraphRevision { get; init; }

    public ulong? Execution { get; init; }

    public Guid? SourceNode { get; init; }

    public byte[] Payload { get; init; } = Array.Empty<byte>();
}
