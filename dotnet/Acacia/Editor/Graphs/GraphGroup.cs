using System.Text.Json;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

public sealed record GraphGroup
{
    public GraphGroupId Id { get; init; }

    public string Title { get; init; } = string.Empty;

    public Rect Bounds { get; init; }

    public IReadOnlyList<GraphNodeId> Members { get; init; } = Array.Empty<GraphNodeId>();

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
