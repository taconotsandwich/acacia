namespace Acacia.Editor.Graphs;

public sealed record GraphSchema
{
    public string Domain { get; init; } = string.Empty;

    public uint Version { get; init; }

    public GraphCapabilities Capabilities { get; init; }

    public IReadOnlyList<GraphTypeDescriptor> Types { get; init; } = Array.Empty<GraphTypeDescriptor>();

    public IReadOnlyList<EdgeKindDescriptor> Edges { get; init; } = Array.Empty<EdgeKindDescriptor>();

    public IReadOnlyList<NodeKindDescriptor> Nodes { get; init; } = Array.Empty<NodeKindDescriptor>();

    public IReadOnlyList<GraphTemplate> Templates { get; init; } = Array.Empty<GraphTemplate>();

    public IReadOnlyList<PropertyDescriptor> Settings { get; init; } = Array.Empty<PropertyDescriptor>();

    public IReadOnlyList<VariableTypeDescriptor> VariableTypes { get; init; } = Array.Empty<VariableTypeDescriptor>();

    public IReadOnlyList<GraphPointSurface> PointSurfaces { get; init; } = Array.Empty<GraphPointSurface>();

    public IReadOnlyList<GraphNodePreviewSpec> NodePreviews { get; init; } = Array.Empty<GraphNodePreviewSpec>();

    public IReadOnlyList<GraphSubgraphSpec> Subgraphs { get; init; } = Array.Empty<GraphSubgraphSpec>();

    public NodeKindDescriptor? NodeKind(string key) =>
        Nodes.FirstOrDefault(node => string.Equals(node.Reference, key, StringComparison.Ordinal));

    public GraphTemplate? Template(string key) =>
        Templates.FirstOrDefault(template => string.Equals(template.Reference, key, StringComparison.Ordinal));

    public EdgeKindDescriptor? EdgeKind(string key) =>
        Edges.FirstOrDefault(edge => string.Equals(edge.Reference, key, StringComparison.Ordinal));

    public bool HoldsRegion(string kind) =>
        Nodes.Any(node => node.SemanticParents.Contains(kind, StringComparer.Ordinal));

    public bool OrdersChildren(string kind) => NodeKind(kind)?.OrderedChildren == true;

    public EdgeKindDescriptor? EdgeKindFor(string dataType) =>
        Edges.FirstOrDefault(edge => edge.PortTypes.Contains(dataType, StringComparer.Ordinal))
        ?? Edges.FirstOrDefault(edge => edge.PortTypes.Count == 0);

    public GraphNodePreviewMode NodePreviewMode(string key) =>
        NodePreviews.FirstOrDefault(spec => string.Equals(spec.NodeKind, key, StringComparison.Ordinal))?.Mode
        ?? GraphNodePreviewMode.None;

    public GraphSubgraphSpec? SubgraphSpec(string key) =>
        Subgraphs.FirstOrDefault(spec => string.Equals(spec.NodeKind, key, StringComparison.Ordinal));
}
