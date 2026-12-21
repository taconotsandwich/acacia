using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphDocument
{
    public GraphDocument() { }

    public GraphDocument(GraphId id, string domain, uint domainVersion)
    {
        FormatVersion = 0;
        Id = id;
        Domain = domain;
        DomainVersion = domainVersion;
    }

    public uint FormatVersion { get; init; }

    public GraphId Id { get; init; } = GraphId.Nil;

    public string Domain { get; init; } = string.Empty;

    public uint DomainVersion { get; init; }

    public IReadOnlyDictionary<string, GraphValue> Settings { get; init; } =
        new Dictionary<string, GraphValue>(StringComparer.Ordinal);

    public IReadOnlyList<GraphNode> Nodes { get; init; } = Array.Empty<GraphNode>();

    public IReadOnlyList<GraphEdge> Edges { get; init; } = Array.Empty<GraphEdge>();

    public IReadOnlyList<GraphVariable> Variables { get; init; } = Array.Empty<GraphVariable>();

    public IReadOnlyList<GraphGroup> Groups { get; init; } = Array.Empty<GraphGroup>();

    public IReadOnlyList<GraphNote> Notes { get; init; } = Array.Empty<GraphNote>();

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);

    public GraphNode? Node(NodeId id) => Nodes.FirstOrDefault(node => node.Id == id);

    public (GraphNode Node, GraphPort Port)? Port(PortId id)
    {
        foreach (var node in Nodes)
        {
            foreach (var port in node.Ports)
            {
                if (port.Id == id)
                {
                    return (node, port);
                }
            }
        }

        return null;
    }

    public IReadOnlyList<GraphNode> Children(NodeId? parent) =>
        Nodes
            .Where(node => node.Parent == parent)
            .OrderBy(node => node.Order ?? int.MaxValue)
            .ThenBy(node => node.Id)
            .ToArray();

    public HashSet<NodeId> Subtree(NodeId node)
    {
        var subtree = new HashSet<NodeId> { node };
        var pending = new Stack<NodeId>();
        pending.Push(node);
        while (pending.Count > 0)
        {
            var parent = pending.Pop();
            foreach (var child in Nodes)
            {
                if (child.Parent == parent && subtree.Add(child.Id))
                {
                    pending.Push(child.Id);
                }
            }
        }

        return subtree;
    }
}
