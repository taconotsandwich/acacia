namespace Acacia.Editor.Graphs;

public abstract record GraphElementId
{
    private GraphElementId() { }

    public abstract Guid Value { get; }

    public sealed record Node(NodeId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Port(PortId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Edge(EdgeId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Variable(VariableId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Group(GroupId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }

    public sealed record Note(NoteId Id) : GraphElementId
    {
        public override Guid Value => Id.Value;
    }
}
