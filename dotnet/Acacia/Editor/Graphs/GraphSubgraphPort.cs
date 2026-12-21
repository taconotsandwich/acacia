namespace Acacia.Editor.Graphs;

public sealed record GraphSubgraphPort
{
    public PortDirection Direction { get; init; } = PortDirection.Input;

    public string Name { get; init; } = string.Empty;

    public string DataType { get; init; } = string.Empty;

    public GraphValue? DefaultValue { get; init; }
}
