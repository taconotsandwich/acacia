using System.Numerics;
using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphNote
{
    public NoteId Id { get; init; } = NoteId.Nil;

    public string? Title { get; init; }

    public string Text { get; init; } = string.Empty;

    public Vector2 Position { get; init; }

    public Vector2 Size { get; init; }

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);
}
