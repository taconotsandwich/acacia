namespace Acacia.Editor.Graphs;

public abstract class GraphLiveAdapter
{
    protected GraphLiveAdapter() { }

    protected abstract string InspectionDomain { get; }

    protected abstract GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot);

    internal string CallInspectionDomain() => InspectionDomain;

    internal GraphLiveReading CallMapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot) =>
        MapSnapshot(context, snapshot);
}
