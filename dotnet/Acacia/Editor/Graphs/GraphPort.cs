using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphPort
{
    public PortId Id { get; init; } = PortId.Nil;

    public string Definition { get; init; } = string.Empty;

    public PortDirection Direction { get; init; } = PortDirection.Input;

    public string DataType { get; init; } = string.Empty;

    public PortCapacity Capacity { get; init; } = PortCapacity.Single;

    public GraphValue? DefaultValue { get; init; }

    public int Order { get; init; }

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
