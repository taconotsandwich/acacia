namespace Acacia.Editor.Graphs;

public abstract class GraphNodePreviewProvider
{
    protected GraphNodePreviewProvider() { }

    protected abstract GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request);

    internal GraphNodePreviewAnswer CallPreview(GraphNodePreviewRequest request) => Preview(request);
}
