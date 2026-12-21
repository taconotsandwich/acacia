using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphEdge
{
    public EdgeId Id { get; init; } = EdgeId.Nil;

    public string Kind { get; init; } = string.Empty;

    public GraphEndpoint From { get; init; } = new();

    public GraphEndpoint To { get; init; } = new();

    public int? Order { get; init; }

    public IReadOnlyDictionary<string, GraphValue> Properties { get; init; } =
        new Dictionary<string, GraphValue>(StringComparer.Ordinal);

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
