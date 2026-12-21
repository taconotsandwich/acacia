namespace Acacia.Editor.Graphs;

public sealed record GraphPointSurface
{
    public string NodeKind { get; init; } = string.Empty;

    public string List { get; init; } = string.Empty;

    public string Position { get; init; } = string.Empty;

    public string? Label { get; init; }

    public string XRange { get; init; } = string.Empty;

    public string? YRange { get; init; }
}
