namespace Acacia.Editor.Graphs;

public sealed record PropertyChoice
{
    public string Value { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;
}
