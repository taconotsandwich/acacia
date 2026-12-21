namespace Acacia.Editor.Graphs;

public sealed record GraphChoice
{
    public string Value { get; init; } = string.Empty;

    public string Label { get; init; } = string.Empty;
}
