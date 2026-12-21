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

    public void Validate()
    {
        ValidateKey(Domain, "schema domain");
        ValidateUnique(Types.Select(descriptor => descriptor.Reference), "type");
        ValidateUnique(Edges.Select(descriptor => descriptor.Reference), "edge kind");
        ValidateUnique(Nodes.Select(descriptor => descriptor.Reference), "node kind");
        ValidateUnique(Templates.Select(template => template.Reference), "template");

        foreach (var template in Templates)
        {
            if (
                !string.Equals(template.Document.Domain, Domain, StringComparison.Ordinal)
                || template.Document.DomainVersion != Version
            )
            {
                throw new InvalidOperationException(
                    $"Template '{template.Reference}' is a document of '{template.Document.Domain}' version "
                        + $"{template.Document.DomainVersion}; expected '{Domain}' version {Version}."
                );
            }
        }

        foreach (var setting in Settings)
        {
            ValidateKey(setting.Reference, "setting");
            ValidateKey(setting.ValueType, "setting value type");
        }

        foreach (var variable in VariableTypes)
        {
            ValidateKey(variable.DataType, "variable data type");
        }

        foreach (var surface in PointSurfaces)
        {
            var kind = NodeKind(surface.NodeKind)
                ?? throw new InvalidOperationException(
                    $"Point surface node kind '{surface.NodeKind}' is not declared by schema '{Domain}'."
                );
            ValidateKindProperty(kind, surface.List, "point surface list");
            ValidateKindProperty(kind, surface.XRange, "point surface x_range");
            if (surface.YRange is not null)
            {
                ValidateKindProperty(kind, surface.YRange, "point surface y_range");
            }
        }

        foreach (var preview in NodePreviews)
        {
            ValidateKey(preview.NodeKind, "node preview node kind");
            if (NodeKind(preview.NodeKind) is null)
            {
                throw new InvalidOperationException(
                    $"Node preview kind '{preview.NodeKind}' is not declared by schema '{Domain}'."
                );
            }
        }

        foreach (var subgraph in Subgraphs)
        {
            ValidateKey(subgraph.NodeKind, "subgraph node kind");
            ValidateKey(subgraph.AssetProperty, "subgraph asset property");
            var kind = NodeKind(subgraph.NodeKind)
                ?? throw new InvalidOperationException(
                    $"Subgraph node kind '{subgraph.NodeKind}' is not declared by schema '{Domain}'."
                );
            ValidateKindProperty(kind, subgraph.AssetProperty, "subgraph asset property");
        }
    }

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

    private static void ValidateUnique(IEnumerable<string> keys, string label)
    {
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var key in keys)
        {
            ValidateKey(key, label);
            if (!seen.Add(key))
            {
                throw new InvalidOperationException($"Duplicate {label} descriptor key '{key}'.");
            }
        }
    }

    private static void ValidateKey(string key, string label)
    {
        if (string.IsNullOrEmpty(key) || !string.Equals(key.Trim(), key, StringComparison.Ordinal))
        {
            throw new InvalidOperationException($"Invalid {label} descriptor key '{key}'.");
        }

        foreach (var ch in key)
        {
            if (ch > 0x7F || char.IsControl(ch))
            {
                throw new InvalidOperationException($"Invalid {label} descriptor key '{key}'.");
            }
        }
    }

    private static void ValidateKindProperty(NodeKindDescriptor kind, string property, string label)
    {
        if (!kind.Properties.Any(candidate => string.Equals(candidate.Reference, property, StringComparison.Ordinal)))
        {
            throw new InvalidOperationException(
                $"Node kind '{kind.Reference}' declares no property '{property}' for {label}."
            );
        }
    }
}
