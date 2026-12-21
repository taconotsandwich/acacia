namespace Acacia.Editor.Graphs;

public sealed record GraphListValue
{
    public string ElementType { get; init; } = string.Empty;

    public IReadOnlyList<GraphValue> Values { get; init; } = Array.Empty<GraphValue>();
}
