namespace Acacia.Editor.Graphs;

public abstract record GraphNodePreviewPayload
{
    private GraphNodePreviewPayload() { }

    public sealed record Pending : GraphNodePreviewPayload;

    public sealed record Rgba8(uint Width, uint Height, byte[] Pixels) : GraphNodePreviewPayload;

    public sealed record Summary(string Text, string Detail) : GraphNodePreviewPayload;

    public sealed record Unavailable : GraphNodePreviewPayload;

    public sealed record Failed(string Message) : GraphNodePreviewPayload;
}
