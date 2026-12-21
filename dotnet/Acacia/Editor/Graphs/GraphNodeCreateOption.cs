namespace Acacia.Editor.Graphs;

public sealed record GraphNodeCreateOption
{
    public string Kind { get; init; } = string.Empty;

    public string Label { get; init; } = string.Empty;

    public string Category { get; init; } = string.Empty;
}
