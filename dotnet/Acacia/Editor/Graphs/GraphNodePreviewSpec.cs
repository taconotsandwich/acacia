namespace Acacia.Editor.Graphs;

public sealed record GraphNodePreviewSpec
{
    public string NodeKind { get; init; } = string.Empty;

    public GraphNodePreviewMode Mode { get; init; } = GraphNodePreviewMode.None;
}
