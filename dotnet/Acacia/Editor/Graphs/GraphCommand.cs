using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

public abstract record GraphCommand
{
    private GraphCommand() { }

    public sealed record CreateNode(GraphNode Node) : GraphCommand;

    public sealed record DeleteElements(IReadOnlyList<GraphElementId> Elements) : GraphCommand;

    public sealed record MoveNodes(IReadOnlyDictionary<NodeId, Vector2> Positions) : GraphCommand;

    public sealed record ResizeNode(NodeId Node, Vector2? Size) : GraphCommand;

    public sealed record SetNodeProperty(NodeId Node, string Property, GraphValue? Value) : GraphCommand;

    public sealed record SetNodeParent(NodeId Node, NodeId? Parent, int? Order) : GraphCommand;

    public sealed record ReorderChildren(NodeId Parent, IReadOnlyList<NodeId> Children) : GraphCommand;

    public sealed record CreatePort(NodeId Node, GraphPort Port) : GraphCommand;

    public sealed record RemovePort(NodeId Node, PortId Port) : GraphCommand;

    public sealed record ReorderPort(NodeId Node, PortId Port, int Order) : GraphCommand;

    public sealed record SetPortDefault(NodeId Node, PortId Port, GraphValue? Value) : GraphCommand;

    public sealed record Connect(GraphEdge Edge) : GraphCommand;

    public sealed record ReplaceConnection(GraphEdge Edge) : GraphCommand;

    public sealed record Disconnect(EdgeId Edge) : GraphCommand;

    public sealed record SetEdgeProperty(EdgeId Edge, string Property, GraphValue? Value) : GraphCommand;

    public sealed record CreateVariable(GraphVariable Variable) : GraphCommand;

    public sealed record RenameVariable(VariableId Variable, string Name) : GraphCommand;

    public sealed record SetVariableDefault(VariableId Variable, GraphValue? Value) : GraphCommand;

    public sealed record DeleteVariable(VariableId Variable) : GraphCommand;

    public sealed record SetGraphSetting(string Setting, GraphValue? Value) : GraphCommand;

    public sealed record CreateGroup(GraphGroup Group) : GraphCommand;

    public sealed record MoveIntoGroup(GroupId Group, IReadOnlyList<NodeId> Nodes) : GraphCommand;

    public sealed record RemoveFromGroup(GroupId Group, IReadOnlyList<NodeId> Nodes) : GraphCommand;

    public sealed record SetGroupBounds(GroupId Group, Rect Bounds) : GraphCommand;

    public sealed record CreateNote(GraphNote Note) : GraphCommand;

    public sealed record EditNote(NoteId Note, string? Title, string Text) : GraphCommand;

    public sealed record MoveNote(NoteId Note, Vector2 Position) : GraphCommand;

    public sealed record ResizeNote(NoteId Note, Vector2 Size) : GraphCommand;

    public sealed record PasteFragment(GraphFragment Fragment, Vector2 Offset, NodeId? Parent) : GraphCommand;
}
