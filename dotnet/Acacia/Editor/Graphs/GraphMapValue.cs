namespace Acacia.Editor.Graphs;

public sealed record GraphMapValue
{
    public string ValueType { get; init; } = string.Empty;

    public IReadOnlyDictionary<string, GraphValue> Values { get; init; } =
        new Dictionary<string, GraphValue>(StringComparer.Ordinal);
}
