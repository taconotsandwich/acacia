using System.Numerics;
using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphNode
{
    public NodeId Id { get; init; } = NodeId.Nil;

    public string Kind { get; init; } = string.Empty;

    public uint KindVersion { get; init; }

    public Vector2 Position { get; init; }

    public Vector2? AuthoredSize { get; init; }

    public NodeId? Parent { get; init; }

    public int? Order { get; init; }

    public IReadOnlyDictionary<string, GraphValue> Properties { get; init; } =
        new Dictionary<string, GraphValue>(StringComparer.Ordinal);

    public IReadOnlyList<GraphPort> Ports { get; init; } = Array.Empty<GraphPort>();

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
