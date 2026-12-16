namespace Acacia.Editor.Inspection;

/// <summary>
/// The component editors and field drawers of one startup session: for each
/// component type the editor, and for each inspector attribute the drawer,
/// declared at the highest level. Each editor is created the first time its
/// section shows or one of its hooks runs, and kept for the session; each
/// field a drawer draws gets a drawer of its own. The declarations create one
/// more of each to ask whether it supports multi-edit.
/// </summary>
internal sealed partial class ComponentEditorRegistry
{
    private readonly IReadOnlyDictionary<string, Chosen<ComponentEditorEntry>> _entries;
    private readonly IReadOnlyDictionary<string, Chosen<FieldDrawerEntry>> _drawers;
    private readonly Dictionary<string, ComponentEditor> _created = new(StringComparer.Ordinal);

    private ComponentEditorRegistry(
        IReadOnlyDictionary<string, Chosen<ComponentEditorEntry>> entries,
        IReadOnlyDictionary<string, Chosen<FieldDrawerEntry>> drawers
    )
    {
        _entries = entries;
        _drawers = drawers;
    }

    /// <summary>
    /// Pick one editor per component type and one drawer per attribute type.
    /// Two assemblies declaring either for one type at the level that would
    /// win is a load error, as two in one assembly is a compile error.
    /// </summary>
    public static ComponentEditorRegistry Create(
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)> editors,
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)> drawers
    ) =>
        new(
            Choose(
                editors,
                editor => editor.ComponentType,
                editor => editor.EditorType,
                "edit",
                "one ComponentEditor<T> per component type may be declared there."
            ),
            Choose(
                drawers,
                drawer => drawer.Attribute,
                drawer => drawer.DrawerType,
                "draw",
                "one FieldDrawer per attribute type may be declared there."
            )
        );

    /// <summary>
    /// The chosen editors with their levels, so the host can choose again
    /// between them and the editors of other providers.
    /// </summary>
    public IReadOnlyList<ComponentEditorDeclaration> Declarations =>
        _entries
            .Values.OrderBy(chosen => chosen.Entry.ComponentType, StringComparer.Ordinal)
            .Select(chosen => new ComponentEditorDeclaration(
                chosen.Entry.ComponentType,
                chosen.Entry.EditorType,
                LevelName(chosen.Level),
                chosen.Entry.Create().MultiEditSupported
            ))
            .ToArray();

    public IReadOnlyList<FieldDrawerDeclaration> FieldDrawerDeclarations =>
        _drawers
            .Values.OrderBy(chosen => chosen.Entry.Attribute, StringComparer.Ordinal)
            .Select(chosen => new FieldDrawerDeclaration(
                chosen.Entry.Attribute,
                chosen.Entry.DrawerType,
                LevelName(chosen.Level),
                chosen.Entry.Create().SupportsMultiEdit
            ))
            .ToArray();

    /// <summary>The level's name in the declaration document.</summary>
    private static string LevelName(ComponentEditorLevel level) => level.ToString().ToLowerInvariant();

    public ComponentEditorReply Run(ComponentEditorRequest request)
    {
        return Editor(request.ComponentType).Run(request);
    }

    private ComponentEditor Editor(string componentType)
    {
        if (!_entries.TryGetValue(componentType, out var entry))
        {
            throw new InvalidOperationException($"No component editor edits '{componentType}'.");
        }

        if (!_created.TryGetValue(componentType, out var editor))
        {
            editor = entry.Entry.Create();
            _created.Add(componentType, editor);
        }

        return editor;
    }

    private FieldDrawer Drawer(string attribute) =>
        _drawers.TryGetValue(attribute, out var entry)
            ? entry.Entry.Create()
            : throw new InvalidOperationException($"No field drawer draws '{attribute}'.");

    private static Dictionary<string, Chosen<TEntry>> Choose<TEntry>(
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<TEntry> Entries)> sources,
        Func<TEntry, string> key,
        Func<TEntry, string> type,
        string verb,
        string rule
    )
    {
        var chosen = new Dictionary<string, Chosen<TEntry>>(StringComparer.Ordinal);
        var declared = sources.SelectMany(source =>
            source.Entries.Select(entry => (source.Level, source.Assembly, Entry: entry))
        );
        foreach (var group in declared.GroupBy(declaration => key(declaration.Entry), StringComparer.Ordinal))
        {
            var level = group.Max(declaration => declaration.Level);
            var winners = group.Where(declaration => declaration.Level == level).ToArray();
            if (winners.Length > 1)
            {
                var names = string.Join(
                    " and ",
                    winners.Select(declaration => $"'{type(declaration.Entry)}' ({declaration.Assembly})")
                );
                throw new InvalidOperationException(
                    $"{names} both {verb} '{group.Key}' at the {level.ToString().ToLowerInvariant()} level; {rule}"
                );
            }

            chosen.Add(group.Key, new Chosen<TEntry>(level, winners[0].Entry));
        }

        return chosen;
    }

    /// <summary>The entry a level chose, with that level.</summary>
    private readonly record struct Chosen<TEntry>(ComponentEditorLevel Level, TEntry Entry);
}
