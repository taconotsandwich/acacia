using System.Numerics;

namespace Acacia.Editor.Graphs;

public abstract record GraphContextTarget
{
    private GraphContextTarget() { }

    public sealed record Canvas(Vector2 Position) : GraphContextTarget;

    public sealed record Node(GraphNodeId Id) : GraphContextTarget;

    public sealed record Edge(GraphEdgeId Id) : GraphContextTarget;

    public sealed record Port(GraphPortId Id) : GraphContextTarget;

    public sealed record Selection(IReadOnlyList<GraphElementId> Elements) : GraphContextTarget;
}
