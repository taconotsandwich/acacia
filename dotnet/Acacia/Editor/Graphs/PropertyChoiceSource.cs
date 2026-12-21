namespace Acacia.Editor.Graphs;

public sealed record PropertyChoiceSource
{
    public string Domain { get; init; } = string.Empty;

    public string Source { get; init; } = string.Empty;

    public IReadOnlyList<string> From { get; init; } = Array.Empty<string>();

    public string? Filter { get; init; }

    public string? FilterFrom { get; init; }
}
