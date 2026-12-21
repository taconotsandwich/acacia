namespace Acacia.Editor.Graphs;

public sealed record GraphNodePreviewAnswer
{
    public NodeId Node { get; init; } = NodeId.Nil;

    public GraphNodePreviewPayload Payload { get; init; } = new GraphNodePreviewPayload.Unavailable();
}
