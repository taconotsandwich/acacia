using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

public abstract record GraphCommand
{
    private GraphCommand() { }

    public sealed record CreateNode(GraphNode Node) : GraphCommand;

    public sealed record DeleteElements(IReadOnlyList<GraphElementId> Elements) : GraphCommand;

    public sealed record MoveNodes(IReadOnlyDictionary<GraphNodeId, Vector2> Positions) : GraphCommand;

    public sealed record ResizeNode(GraphNodeId Node, Vector2? Size) : GraphCommand;

    public sealed record SetNodeProperty(GraphNodeId Node, string Property, GraphValue? Value) : GraphCommand;

    public sealed record SetNodeParent(GraphNodeId Node, GraphNodeId? Parent, int? Order) : GraphCommand;

    public sealed record ReorderChildren(GraphNodeId Parent, IReadOnlyList<GraphNodeId> Children) : GraphCommand;

    public sealed record CreatePort(GraphNodeId Node, GraphPort Port) : GraphCommand;

    public sealed record RemovePort(GraphNodeId Node, GraphPortId Port) : GraphCommand;

    public sealed record ReorderPort(GraphNodeId Node, GraphPortId Port, int Order) : GraphCommand;

    public sealed record SetPortDefault(GraphNodeId Node, GraphPortId Port, GraphValue? Value) : GraphCommand;

    public sealed record Connect(GraphEdge Edge) : GraphCommand;

    public sealed record ReplaceConnection(GraphEdge Edge) : GraphCommand;

    public sealed record Disconnect(GraphEdgeId Edge) : GraphCommand;

    public sealed record SetEdgeProperty(GraphEdgeId Edge, string Property, GraphValue? Value) : GraphCommand;

    public sealed record CreateVariable(GraphVariable Variable) : GraphCommand;

    public sealed record RenameVariable(GraphVariableId Variable, string Name) : GraphCommand;

    public sealed record SetVariableDefault(GraphVariableId Variable, GraphValue? Value) : GraphCommand;

    public sealed record DeleteVariable(GraphVariableId Variable) : GraphCommand;

    public sealed record SetGraphSetting(string Setting, GraphValue? Value) : GraphCommand;

    public sealed record CreateGroup(GraphGroup Group) : GraphCommand;

    public sealed record MoveIntoGroup(GraphGroupId Group, IReadOnlyList<GraphNodeId> Nodes) : GraphCommand;

    public sealed record RemoveFromGroup(GraphGroupId Group, IReadOnlyList<GraphNodeId> Nodes) : GraphCommand;

    public sealed record SetGroupBounds(GraphGroupId Group, Rect Bounds) : GraphCommand;

    public sealed record CreateNote(GraphNote Note) : GraphCommand;

    public sealed record EditNote(GraphNoteId Note, string? Title, string Text) : GraphCommand;

    public sealed record MoveNote(GraphNoteId Note, Vector2 Position) : GraphCommand;

    public sealed record ResizeNote(GraphNoteId Note, Vector2 Size) : GraphCommand;

    public sealed record PasteFragment(GraphFragment Fragment, Vector2 Offset, GraphNodeId? Parent) : GraphCommand;
}
