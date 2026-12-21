namespace Acacia.Editor.Graphs;

public sealed record GraphContextAction
{
    public string Id { get; init; } = string.Empty;

    public string Label { get; init; } = string.Empty;

    public string? Category { get; init; }

    public string? Shortcut { get; init; }

    public bool Enabled { get; init; } = true;
}
