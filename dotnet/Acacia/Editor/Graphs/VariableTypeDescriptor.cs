namespace Acacia.Editor.Graphs;

public sealed record VariableTypeDescriptor
{
    public string DataType { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public GraphValue? DefaultValue { get; init; }
}
