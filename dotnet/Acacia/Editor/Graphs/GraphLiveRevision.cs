namespace Acacia.Editor.Graphs;

public sealed record GraphLiveRevision
{
    public GraphId Graph { get; init; }

    public ulong Revision { get; init; }
}
