namespace Acacia.Editor.Inspection;

/// <summary>Where an editor assembly comes from; a higher level's component editor wins.</summary>
internal enum ComponentEditorLevel
{
    /// <summary>Acacia.Editor itself.</summary>
    Engine,

    /// <summary>An editor plugin assembly the editor is configured to load.</summary>
    Package,

    /// <summary>The open project's script assembly.</summary>
    Project,
}

/// <summary>
/// The component editors of one startup session: for each component type,
/// the one declared at the highest level. Each editor is created the first
/// time one of its hooks runs and kept for the session.
/// </summary>
internal sealed class ComponentEditorRegistry
{
    private readonly IReadOnlyDictionary<string, ComponentEditorEntry> entries;
    private readonly Dictionary<string, ComponentEditor> created = new(StringComparer.Ordinal);

    private ComponentEditorRegistry(IReadOnlyDictionary<string, ComponentEditorEntry> entries) =>
        this.entries = entries;

    /// <summary>
    /// Pick one editor per component type. Two assemblies declaring an editor
    /// for one type at the level that would win is a load error, as two
    /// editors in one assembly is a compile error.
    /// </summary>
    public static ComponentEditorRegistry Create(
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)> sources)
    {
        var chosen = new Dictionary<string, ComponentEditorEntry>(StringComparer.Ordinal);
        var declared = sources.SelectMany(source =>
            source.Editors.Select(editor => (source.Level, source.Assembly, Editor: editor)));
        foreach (var group in declared.GroupBy(entry => entry.Editor.ComponentType, StringComparer.Ordinal))
        {
            var level = group.Max(entry => entry.Level);
            var winners = group.Where(entry => entry.Level == level).ToArray();
            if (winners.Length > 1)
            {
                var names = string.Join(
                    " and ",
                    winners.Select(entry => $"'{entry.Editor.EditorType}' ({entry.Assembly})"));
                throw new InvalidOperationException(
                    $"{names} both edit '{group.Key}' at the {level.ToString().ToLowerInvariant()} level; " +
                    "one ComponentEditor<T> per component type may be declared there.");
            }

            chosen.Add(group.Key, winners[0].Editor);
        }

        return new ComponentEditorRegistry(chosen);
    }

    public IReadOnlyList<ComponentEditorDeclaration> Declarations =>
        entries.Values
            .OrderBy(entry => entry.ComponentType, StringComparer.Ordinal)
            .Select(entry => new ComponentEditorDeclaration(entry.ComponentType, entry.EditorType))
            .ToArray();

    public ComponentEditorReply Run(ComponentEditorRequest request)
    {
        if (!entries.TryGetValue(request.ComponentType, out var entry))
        {
            throw new InvalidOperationException($"No component editor edits '{request.ComponentType}'.");
        }

        if (!created.TryGetValue(request.ComponentType, out var editor))
        {
            editor = entry.Create();
            created.Add(request.ComponentType, editor);
        }

        return editor.Run(request);
    }
}
