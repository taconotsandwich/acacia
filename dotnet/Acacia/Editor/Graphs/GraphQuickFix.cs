namespace Acacia.Editor.Graphs;

public sealed record GraphQuickFix
{
    public string Key { get; init; } = string.Empty;

    public string Label { get; init; } = string.Empty;
}
