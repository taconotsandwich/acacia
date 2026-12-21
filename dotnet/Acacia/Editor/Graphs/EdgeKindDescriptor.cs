namespace Acacia.Editor.Graphs;

public sealed record EdgeKindDescriptor
{
    public string Reference { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public IReadOnlyList<PropertyDescriptor> Properties { get; init; } = Array.Empty<PropertyDescriptor>();

    public IReadOnlyList<string> PortTypes { get; init; } = Array.Empty<string>();

    public IReadOnlyDictionary<string, GraphValue> DefaultProperties()
    {
        var result = new Dictionary<string, GraphValue>(StringComparer.Ordinal);
        foreach (var property in Properties)
        {
            if (property.DefaultValue is not null)
            {
                result[property.Reference] = property.DefaultValue;
            }
        }

        return result;
    }
}
