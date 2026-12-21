namespace Acacia.Editor.Graphs;

public abstract class GraphNodePreviewProvider
{
    protected GraphNodePreviewProvider() { }

    public abstract string GraphDomain { get; }

    public abstract GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request);
}
