namespace Acacia.Editor.Graphs;

public sealed record GraphEndpoint
{
    public NodeId Node { get; init; } = NodeId.Nil;

    public PortId? Port { get; init; }
}
