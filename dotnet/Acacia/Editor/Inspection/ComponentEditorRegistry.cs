using System.Globalization;
using Acacia.Editor.World;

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
    private readonly Action _onWrite;
    private readonly Dictionary<string, ComponentEditor> _created = new(StringComparer.Ordinal);

    private ComponentEditorRegistry(
        IReadOnlyDictionary<string, Chosen<ComponentEditorEntry>> entries,
        IReadOnlyDictionary<string, Chosen<FieldDrawerEntry>> drawers,
        Action onWrite
    )
    {
        _entries = entries;
        _drawers = drawers;
        _onWrite = onWrite ?? throw new ArgumentNullException(nameof(onWrite));
    }

    /// <summary>
    /// Pick one editor per component type and one drawer per attribute type.
    /// Two assemblies declaring either for one type at the level that would
    /// win is a load error, as two in one assembly is a compile error.
    /// </summary>
    public static ComponentEditorRegistry Create(
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<ComponentEditorEntry> Editors)> editors,
        IEnumerable<(ComponentEditorLevel Level, string Assembly, IReadOnlyList<FieldDrawerEntry> Drawers)> drawers,
        Action onWrite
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
            ),
            onWrite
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

    private readonly Dictionary<string, ShownSection> _shown = new(StringComparer.Ordinal);

    /// <summary>
    /// Show the Inspector's sections for component types with an editor and
    /// for fields a drawer draws: a section no longer listed, or listed with
    /// another field, goes, in id order, which runs its editor's OnDisable;
    /// then each new one runs its editor's OnEnable and CreateInspectorGui,
    /// or a new drawer's CreateFieldGui. One that throws is reported, runs
    /// OnDisable as cleanup and shows its default rows. Returns what each
    /// section shows, in the order listed.
    /// </summary>
    /// <exception cref="ArgumentException">A section does not list its node first.</exception>
    public IReadOnlyList<ComponentEditorGuiLayout> Show(IReadOnlyList<ComponentEditorSection> sections)
    {
        if (
            sections.FirstOrDefault(section => section.Nodes is not [var first, ..] || first != section.Node) is
            { } unlisted
        )
        {
            throw new ArgumentException($"Inspector section '{unlisted.Id}' must list its node first.");
        }

        var listed = new Dictionary<string, ComponentEditorSection>(StringComparer.Ordinal);
        foreach (var section in sections)
        {
            listed.TryAdd(section.Id, section);
        }

        var gone = _shown
            .Where(pair => !listed.TryGetValue(pair.Key, out var section) || section != pair.Value.Section)
            .Select(pair => pair.Key)
            .Order(StringComparer.Ordinal)
            .ToArray();
        foreach (var id in gone)
        {
            Hide(id);
        }

        var layouts = new List<ComponentEditorGuiLayout>(sections.Count);
        foreach (var section in sections)
        {
            if (!_shown.TryGetValue(section.Id, out var open))
            {
                open = Open(section);
                _shown[section.Id] = open;
            }

            layouts.Add(
                new ComponentEditorGuiLayout(
                    section.Id,
                    open.Gui.DocumentPath,
                    (open.Gui as InspectorGui)?.DefaultFields switch
                    {
                        InspectorDefaultFields.BeforeDocument => ComponentEditorGuiLayout.BeforeDocument,
                        InspectorDefaultFields.AfterDocument => ComponentEditorGuiLayout.AfterDocument,
                        _ => null,
                    },
                    open.Instance
                )
            );
        }

        return layouts;
    }

    /// <summary>
    /// Bind each shown section's GUI to the canvas the editor mounted its
    /// document on, then run the handlers of the actions that canvas raised
    /// since the last call. Canvases of other surfaces are left alone.
    /// </summary>
    public void Present(
        IReadOnlyDictionary<string, ulong> canvases,
        IReadOnlyDictionary<string, WireUIEvent[]>? events,
        IReadOnlyDictionary<string, ulong> instances
    )
    {
        ArgumentNullException.ThrowIfNull(canvases);
        ArgumentNullException.ThrowIfNull(instances);
        foreach (var (id, open) in _shown.ToArray())
        {
            if (!_shown.TryGetValue(id, out var current) || !ReferenceEquals(current, open))
            {
                continue;
            }

            if (!canvases.TryGetValue(id, out var canvas))
            {
                open.Session.Unmount();
                continue;
            }

            string key = canvas.ToString(CultureInfo.InvariantCulture);
            WireUIEvent[]? canvasEvents = null;
            events?.TryGetValue(key, out canvasEvents);
            ulong documentInstance = 0;
            instances.TryGetValue(key, out documentInstance);
            open.Session.PresentAndDispatch(
                canvas,
                canvasEvents,
                EditorSurfaceSession.Owner($"The inspector GUI of '{id}'", open.DeclaredBy),
                () => _shown.TryGetValue(id, out var latest) && ReferenceEquals(latest, open),
                documentInstance
            );
        }
    }

    /// <summary>Hide every shown section, in id order, before the editor code unloads.</summary>
    public void Close()
    {
        foreach (var id in _shown.Keys.Order(StringComparer.Ordinal).ToArray())
        {
            Hide(id);
        }
    }

    private ShownSection Open(ComponentEditorSection section)
    {
        if (section.Field is { } field)
        {
            return OpenField(section, field);
        }

        var nodes = section.Nodes.Select(id => new NodeRef(id)).ToArray();
        var gui = new InspectorGui(nodes, _onWrite);
        ComponentEditor? editor = null;
        try
        {
            editor = Editor(section.ComponentType);
            editor.Enable();
            editor.BuildInspectorGui(gui);
            return new ShownSection(section, gui, editor, editor.GetType());
        }
        catch (Exception error)
        {
            EditorReports.Error($"The {section.ComponentType} component editor failed to show its section: {error}");
            if (editor is not null)
            {
                try
                {
                    editor.Disable();
                }
                catch (Exception cleanup)
                {
                    EditorReports.Error($"The {section.ComponentType} component editor's cleanup failed: {cleanup}");
                }
            }

            var fallback = new InspectorGui(nodes, _onWrite);
            fallback.AddDefaultFields();
            return new ShownSection(section, fallback, null, null);
        }
    }

    private ShownSection OpenField(ComponentEditorSection section, DrawnField field)
    {
        var gui = new EditorGui(EditorApplication.RepaintAll, _onWrite);
        try
        {
            var handle = new FieldHandle(
                section.Nodes.Select(id => new NodeRef(id)).ToArray(),
                new ComponentTypeRef(section.ComponentType, section.ComponentType),
                new PropertyPath(field.Path),
                field.Label,
                field.Arguments
            );
            var drawer = Drawer(field.Attribute);
            drawer.CreateFieldGui(gui, handle);
            return new ShownSection(section, gui, null, drawer.GetType());
        }
        catch (Exception error)
        {
            EditorReports.Error(
                $"The field drawer of '{field.Path}' on {section.ComponentType} failed to show the field: {error}"
            );
            return new ShownSection(section, new EditorGui(EditorApplication.RepaintAll, _onWrite), null, null);
        }
    }

    private void Hide(string id)
    {
        if (!_shown.Remove(id, out var open) || open.Editor is null)
        {
            return;
        }

        try
        {
            open.Editor.Disable();
        }
        catch (Exception error)
        {
            EditorReports.Error($"The component editor of '{id}' failed to disable: {error}");
        }
    }

    /// <param name="section">The section as listed when it showed.</param>
    /// <param name="gui">What the section shows.</param>
    /// <param name="editor">
    /// The editor it enabled, or null for a drawn field or when a failure left
    /// it the default rows.
    /// </param>
    /// <param name="declaredBy">
    /// The extension type of the editor or field drawer whose handlers the
    /// section runs, or null when a failure left it the default rows.
    /// </param>
    private sealed class ShownSection(
        ComponentEditorSection section,
        EditorGui gui,
        ComponentEditor? editor,
        Type? declaredBy
    )
    {
        public ComponentEditorSection Section { get; } = section;

        public EditorSurfaceSession Session { get; } = new(gui);

        public EditorGui Gui => Session.Gui;

        public ComponentEditor? Editor { get; } = editor;

        public Type? DeclaredBy { get; } = declaredBy;

        public ulong Instance => Session.Instance;
    }
}
