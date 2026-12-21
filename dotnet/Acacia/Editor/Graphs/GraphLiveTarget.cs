namespace Acacia.Editor.Graphs;

public sealed record GraphLiveTarget
{
    public Guid Entity { get; init; }

    public string Label { get; init; } = string.Empty;
}
