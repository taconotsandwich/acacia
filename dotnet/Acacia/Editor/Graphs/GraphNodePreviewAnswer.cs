namespace Acacia.Editor.Graphs;

public sealed record GraphNodePreviewAnswer
{
    public GraphNodeId Node { get; init; }

    public GraphNodePreviewPayload Payload { get; init; } = new GraphNodePreviewPayload.Unavailable();
}
