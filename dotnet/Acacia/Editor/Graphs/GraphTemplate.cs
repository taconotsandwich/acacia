namespace Acacia.Editor.Graphs;

public sealed record GraphTemplate
{
    public string Reference { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public GraphDocument Document { get; init; } = new();

    public string? NameSetting { get; init; }

    public GraphDocument Instantiate(string name)
    {
        var settings = new Dictionary<string, GraphValue>(Document.Settings, StringComparer.Ordinal);
        if (NameSetting is not null)
        {
            settings[NameSetting] = new GraphValue.String(name);
        }

        return Document with
        {
            Id = GraphId.New(),
            Settings = settings,
        };
    }
}
