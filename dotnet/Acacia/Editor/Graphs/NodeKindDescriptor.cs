using System.Numerics;

namespace Acacia.Editor.Graphs;

public sealed record NodeKindDescriptor
{
    public string Reference { get; init; } = string.Empty;

    public int Version { get; init; }

    public string Title { get; init; } = string.Empty;

    public string Category { get; init; } = string.Empty;

    public string? Icon { get; init; }

    public IReadOnlyList<string> SearchTerms { get; init; } = Array.Empty<string>();

    public string? Documentation { get; init; }

    public IReadOnlyList<PortDescriptor> Ports { get; init; } = Array.Empty<PortDescriptor>();

    public IReadOnlyList<PropertyDescriptor> Properties { get; init; } = Array.Empty<PropertyDescriptor>();

    public NodeCapabilities Capabilities { get; init; }

    public DynamicPortPolicy DynamicPorts { get; init; } = DynamicPortPolicy.None;

    public IReadOnlyList<string> SemanticParents { get; init; } = Array.Empty<string>();

    public string? ViewKey { get; init; }

    public string? InstanceKind { get; init; }

    public bool OrderedChildren { get; init; }

    public bool AllowsParent(string? parent) =>
        parent is null ? SemanticParents.Count == 0 : SemanticParents.Contains(parent, StringComparer.Ordinal);

    public GraphNode Instantiate(Vector2 position, GraphNode? parent = null)
    {
        if (parent is null && SemanticParents.Count > 0)
        {
            throw new InvalidOperationException(
                $"Node kind '{Reference}' must be placed inside one of its semantic parents."
            );
        }

        if (parent is not null && !SemanticParents.Contains(parent.Kind, StringComparer.Ordinal))
        {
            throw new InvalidOperationException(
                $"Node kind '{Reference}' cannot be placed inside node kind '{parent.Kind}'."
            );
        }

        foreach (var port in Ports)
        {
            if (port.Flags.HasFlag(PortFlags.Dynamic) && !AllowsDynamic(DynamicPorts, port.Direction))
            {
                throw new InvalidOperationException(
                    $"Node kind '{Reference}' declares dynamic port '{port.Reference}' "
                        + $"outside its {DynamicPorts} policy."
                );
            }
        }

        var properties = new Dictionary<string, GraphValue>(StringComparer.Ordinal);
        foreach (var property in Properties)
        {
            if (property.DefaultValue is not null)
            {
                properties[property.Reference] = property.DefaultValue;
            }
        }

        return new GraphNode
        {
            Id = GraphNodeId.New(),
            Kind = InstanceKind ?? Reference,
            KindVersion = Version,
            Position = position,
            Parent = parent?.Id,
            Properties = properties,
            Ports = Ports
                .Select(port => new GraphPort
                {
                    Id = GraphPortId.New(),
                    Definition = port.Reference,
                    Direction = port.Direction,
                    DataType = port.DataType,
                    Capacity = port.Capacity,
                    DefaultValue = port.DefaultValue,
                    Order = port.Order,
                })
                .ToArray(),
        };
    }

    private static bool AllowsDynamic(DynamicPortPolicy policy, PortDirection direction) =>
        (policy, direction) switch
        {
            (DynamicPortPolicy.Inputs or DynamicPortPolicy.InputsAndOutputs, PortDirection.Input) => true,
            (DynamicPortPolicy.Outputs or DynamicPortPolicy.InputsAndOutputs, PortDirection.Output) => true,
            _ => false,
        };
}
