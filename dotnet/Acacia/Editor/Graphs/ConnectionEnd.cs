namespace Acacia.Editor.Graphs;

public sealed record ConnectionEnd
{
    public GraphNode Node { get; init; } = new();

    public GraphPort Port { get; init; } = new();
}
