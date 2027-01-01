using System.Text.Json;

namespace Acacia.Editor.Graphs;

public sealed record GraphFragment
{
    public GraphFragment() { }

    public GraphFragment(string domain)
    {
        FormatVersion = 0;
        Domain = domain;
    }

    public int FormatVersion { get; init; }

    public string Domain { get; init; } = string.Empty;

    public IReadOnlyList<GraphNode> Nodes { get; init; } = Array.Empty<GraphNode>();

    public IReadOnlyList<GraphEdge> Edges { get; init; } = Array.Empty<GraphEdge>();

    public IReadOnlyList<GraphVariable> Variables { get; init; } = Array.Empty<GraphVariable>();

    public IReadOnlyList<GraphGroup> Groups { get; init; } = Array.Empty<GraphGroup>();

    public IReadOnlyList<GraphNote> Notes { get; init; } = Array.Empty<GraphNote>();

    public IReadOnlyDictionary<string, JsonElement> Extensions { get; init; } =
        new Dictionary<string, JsonElement>(StringComparer.Ordinal);

    public static GraphFragment FromSelection(GraphDocument document, IEnumerable<GraphElementId> selection)
    {
        ArgumentNullException.ThrowIfNull(document);
        ArgumentNullException.ThrowIfNull(selection);

        var nodes = new HashSet<GraphNodeId>();
        var variables = new HashSet<GraphVariableId>();
        var groups = new HashSet<GraphGroupId>();
        var notes = new HashSet<GraphNoteId>();
        foreach (var element in selection)
        {
            switch (element)
            {
                case GraphElementId.Node node:
                    nodes.UnionWith(document.Subtree(node.Id));
                    break;
                case GraphElementId.Variable variable:
                    variables.Add(variable.Id);
                    break;
                case GraphElementId.Group group:
                    groups.Add(group.Id);
                    break;
                case GraphElementId.Note note:
                    notes.Add(note.Id);
                    break;
            }
        }

        return new GraphFragment(document.Domain)
        {
            Nodes = document.Nodes.Where(node => nodes.Contains(node.Id)).ToArray(),
            Edges = document
                .Edges.Where(edge => nodes.Contains(edge.From.Node) && nodes.Contains(edge.To.Node))
                .ToArray(),
            Variables = document.Variables.Where(variable => variables.Contains(variable.Id)).ToArray(),
            Groups = document.Groups.Where(group => groups.Contains(group.Id)).ToArray(),
            Notes = document.Notes.Where(note => notes.Contains(note.Id)).ToArray(),
        };
    }

    public string ToToml() => GraphFragmentToml.Serialize(this);

    public static GraphFragment FromToml(string source) => GraphFragmentToml.Deserialize(source);
}
