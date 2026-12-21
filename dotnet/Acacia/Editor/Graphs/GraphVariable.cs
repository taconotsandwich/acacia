using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphVariable
{
    public VariableId Id { get; init; } = VariableId.Nil;

    public string Name { get; init; } = string.Empty;

    public string DataType { get; init; } = string.Empty;

    public VariableScope Scope { get; init; } = VariableScope.Local;

    public GraphValue? DefaultValue { get; init; }

    public int Order { get; init; }

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
