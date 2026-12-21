using Acacia.Engine;

namespace Acacia.Editor.Graphs;

public sealed record GraphSessionSummary
{
    public GraphSessionId SessionId { get; init; } = GraphSessionId.Nil;

    public AssetId AssetId { get; init; }

    public string SourcePath { get; init; } = string.Empty;

    public string Domain { get; init; } = string.Empty;

    public ulong Revision { get; init; }

    public bool Active { get; init; }
}
