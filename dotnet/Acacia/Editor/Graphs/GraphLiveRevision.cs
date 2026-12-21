namespace Acacia.Editor.Graphs;

public sealed record GraphLiveRevision
{
    public Guid Graph { get; init; }

    public ulong Revision { get; init; }
}
