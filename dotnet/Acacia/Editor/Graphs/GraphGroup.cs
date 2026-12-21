using System.Text.Json;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

public sealed record GraphGroup
{
    public GroupId Id { get; init; } = GroupId.Nil;

    public string Title { get; init; } = string.Empty;

    public Rect Bounds { get; init; }

    public IReadOnlyList<NodeId> Members { get; init; } = Array.Empty<NodeId>();

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
