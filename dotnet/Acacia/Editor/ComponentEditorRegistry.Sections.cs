using System.Text.Json.Nodes;
using Acacia.Editor.World;
using Acacia.Engine.UI;

namespace Acacia.Editor.Inspection;

internal sealed partial class ComponentEditorRegistry
{
    private static long nextInstance;
    private readonly Dictionary<string, ShownSection> shown = new(StringComparer.Ordinal);

    /// <summary>
    /// Show the Inspector's sections for component types with an editor and
    /// for fields a drawer draws: a section no longer listed, or listed with
    /// another field, goes, in id order, which runs its editor's OnDisable;
    /// then each new one runs its editor's OnEnable and CreateInspectorGUI,
    /// or a new drawer's CreateFieldGUI. One that throws is reported, runs
    /// OnDisable as cleanup and shows its default rows. Returns what each
    /// section shows, in the order listed.
    /// </summary>
    public IReadOnlyList<ComponentEditorGuiLayout> Show(IReadOnlyList<ComponentEditorSection> sections)
    {
        var listed = new Dictionary<string, ComponentEditorSection>(StringComparer.Ordinal);
        foreach (var section in sections)
        {
            listed.TryAdd(section.Id, section);
        }

        var gone = shown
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
            if (!shown.TryGetValue(section.Id, out var open))
            {
                open = Open(section);
                shown[section.Id] = open;
            }

            layouts.Add(new ComponentEditorGuiLayout(
                section.Id,
                open.Gui.DocumentPath,
                (open.Gui as InspectorGui)?.DefaultFields switch
                {
                    InspectorDefaultFields.BeforeDocument => ComponentEditorGuiLayout.BeforeDocument,
                    InspectorDefaultFields.AfterDocument => ComponentEditorGuiLayout.AfterDocument,
                    _ => null,
                },
                open.Instance));
        }

        return layouts;
    }

    /// <summary>
    /// Bind each shown section's GUI to the canvas the editor mounted its
    /// document on, then run the handlers of the actions that canvas raised
    /// since the last call. Canvases of other surfaces are left alone.
    /// </summary>
    public void Present(IReadOnlyDictionary<string, ulong> canvases)
    {
        foreach (var (id, canvas) in canvases)
        {
            if (!shown.TryGetValue(id, out var open))
            {
                continue;
            }

            try
            {
                if (open.Canvas != canvas)
                {
                    open.Canvas = canvas;
                    open.Cursor = null;
                    open.Gui.Present(new UiPresentation(new Acacia.Engine.EntityRef(new Acacia.Engine.Entity { Bits = canvas })));
                }

                var actions = EditorActionReads.Unread(
                    open.Gui.Presentation.ReadActions,
                    open.Cursor,
                    failure => EditorReports.Error($"The inspector GUI of '{id}': {failure}"));
                open.Cursor = actions.NextCursor;
                foreach (var action in actions.Events)
                {
                    if (!shown.TryGetValue(id, out var current) || !ReferenceEquals(current, open))
                    {
                        break;
                    }

                    open.Gui.Dispatch(action);
                }
            }
            catch (Exception error)
            {
                EditorReports.Error($"The inspector GUI of '{id}' failed to present: {error}");
            }
        }
    }

    /// <summary>Hide every shown section, in id order, before the editor code unloads.</summary>
    public void Close()
    {
        foreach (var id in shown.Keys.Order(StringComparer.Ordinal).ToArray())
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

        var gui = new InspectorGui(new NodeRef(section.Node));
        ComponentEditor? editor = null;
        try
        {
            editor = Editor(section.ComponentType);
            editor.Enable();
            editor.BuildInspectorGui(gui);
            return new ShownSection(section, gui, editor);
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

            var fallback = new InspectorGui(gui.Node);
            fallback.AddDefaultFields();
            return new ShownSection(section, fallback, null);
        }
    }

    private ShownSection OpenField(ComponentEditorSection section, DrawnField field)
    {
        var gui = new EditorGui(EditorApplication.RepaintAll);
        try
        {
            var handle = new FieldHandle(
                new NodeRef(section.Node),
                new ComponentTypeRef(section.ComponentType, section.ComponentType),
                new PropertyPath(field.Path),
                field.Label,
                field.Arguments);
            Drawer(field.Attribute).CreateFieldGUI(gui, handle);
            return new ShownSection(section, gui, null);
        }
        catch (Exception error)
        {
            EditorReports.Error(
                $"The field drawer of '{field.Path}' on {section.ComponentType} failed to show the field: {error}");
            return new ShownSection(section, new EditorGui(EditorApplication.RepaintAll), null);
        }
    }

    private void Hide(string id)
    {
        if (!shown.Remove(id, out var open) || open.Editor is null)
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
    private sealed class ShownSection(ComponentEditorSection section, EditorGui gui, ComponentEditor? editor)
    {
        public ComponentEditorSection Section { get; } = section;

        public EditorGui Gui { get; } = gui;

        public ComponentEditor? Editor { get; } = editor;

        public ulong Instance { get; } = (ulong)Interlocked.Increment(ref nextInstance);

        public ulong Canvas { get; set; }

        /// <summary>Where the section stopped reading its canvas's actions; null before its first read.</summary>
        public UiActionCursor? Cursor { get; set; }
    }
}

/// <summary>
/// A section of the Inspector, on the one node it shows: for a component type
/// with an editor, or, with <paramref name="Field"/>, for one field of the
/// component a drawer draws.
/// </summary>
internal sealed record ComponentEditorSection(string Id, string Node, string ComponentType, DrawnField? Field = null);

/// <summary>
/// The top-level field a <see cref="FieldDrawer"/> draws: its path, the label
/// of its default row, and the descriptor key and arguments of the inspector
/// attribute drawn.
/// </summary>
internal sealed record DrawnField(string Path, string Label, string Attribute, JsonObject? Arguments)
{
    public bool Equals(DrawnField? other) =>
        other is not null
        && Path == other.Path
        && Label == other.Label
        && Attribute == other.Attribute
        && JsonNode.DeepEquals(Arguments, other.Arguments);

    public override int GetHashCode() => HashCode.Combine(Path, Label, Attribute);
}

/// <summary>
/// What a section shows: the document its GUI loaded, where the default rows
/// go (<c>before</c> or <c>after</c> the document, or null when left out or
/// for a drawn field), and which build of the GUI it is.
/// </summary>
internal sealed record ComponentEditorGuiLayout(string Id, string? Document, string? DefaultFields, ulong Instance)
{
    public const string BeforeDocument = "before";
    public const string AfterDocument = "after";
}
