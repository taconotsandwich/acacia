namespace Acacia.Editor.Graphs;

public abstract class GraphLiveAdapter
{
    protected GraphLiveAdapter() { }

    public abstract string GraphDomain { get; }

    public abstract string InspectionDomain { get; }

    public abstract GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot);
}
