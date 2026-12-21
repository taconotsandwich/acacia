namespace Acacia.Editor.Graphs;

public sealed record PortDescriptor
{
    public string Reference { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public PortDirection Direction { get; init; } = PortDirection.Input;

    public string DataType { get; init; } = string.Empty;

    public PortCapacity Capacity { get; init; } = PortCapacity.Single;

    public int Order { get; init; }

    public PortOrientation Orientation { get; init; } = PortOrientation.Horizontal;

    public GraphValue? DefaultValue { get; init; }

    public PortFlags Flags { get; init; }
}
