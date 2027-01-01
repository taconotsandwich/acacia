namespace Acacia.Editor.Graphs;

public sealed record GraphEndpoint
{
    public GraphNodeId Node { get; init; }

    public GraphPortId? Port { get; init; }
}
