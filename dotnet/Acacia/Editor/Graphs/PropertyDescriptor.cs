namespace Acacia.Editor.Graphs;

public sealed record PropertyDescriptor
{
    public string Reference { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public string ValueType { get; init; } = string.Empty;

    public GraphValue? DefaultValue { get; init; }

    public bool Required { get; init; }

    public IReadOnlyList<PropertyChoice> Choices { get; init; } = Array.Empty<PropertyChoice>();

    public GraphValue? Blank { get; init; }

    public GraphValue? Element { get; init; }

    public PropertyChoiceSource? ChoiceSource { get; init; }

    public GraphValue? FieldValue() =>
        DefaultValue ?? (Choices.Count > 0 ? new GraphValue.Enum(Choices[0].Value) : Blank);
}
