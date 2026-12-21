using System.Numerics;

namespace Acacia.Editor.Graphs;

public abstract record GraphContextTarget
{
    private GraphContextTarget() { }

    public sealed record Canvas(Vector2 Position) : GraphContextTarget;

    public sealed record Node(NodeId Id) : GraphContextTarget;

    public sealed record Edge(EdgeId Id) : GraphContextTarget;

    public sealed record Port(PortId Id) : GraphContextTarget;

    public sealed record Selection(IReadOnlyList<GraphElementId> Elements) : GraphContextTarget;
}
