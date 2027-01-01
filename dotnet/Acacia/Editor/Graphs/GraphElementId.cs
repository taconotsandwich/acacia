namespace Acacia.Editor.Graphs;

public abstract record GraphElementId
{
    private GraphElementId() { }

    public abstract Guid Value { get; }

    public sealed record Node(GraphNodeId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Port(GraphPortId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Edge(GraphEdgeId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Variable(GraphVariableId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Group(GraphGroupId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Note(GraphNoteId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }
}
