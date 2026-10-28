using System.ComponentModel;
using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.Serialization;

namespace Acacia.Editor;

/// <summary>Runs before the old editor code is disabled for a reload or shutdown.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeDeinitializingAttribute : Attribute
{
}

/// <summary>Runs after editor objects are disabled and window fields are captured, before the code unloads.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeUnloadingAttribute : Attribute
{
}

/// <summary>Runs once the new editor assemblies are loaded, before window fields are restored.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeLoadedAttribute : Attribute
{
}

/// <summary>Runs after window fields are restored, before editor objects are enabled.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnCodeInitializingAttribute : Attribute
{
}

/// <summary>Runs when the editor is about to leave edit mode to enter Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnExitingEditModeAttribute : Attribute
{
}

/// <summary>Runs when the editor is about to leave Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnExitingPlayModeAttribute : Attribute
{
}

/// <summary>Runs once the editor is back in edit mode after Play.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class OnEnteringEditModeAttribute : Attribute
{
}

/// <summary>
/// Adds a static method to the editor menu at <see cref="Path"/>. Under
/// <c>Assets/</c> it becomes an asset action and under <c>Create/</c> a
/// create-menu entry. With <see cref="Validate"/> the method instead returns
/// whether the item of the same path can run now.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class MenuItemAttribute : Attribute
{
    public MenuItemAttribute(string path) => Path = path;

    /// <summary>Slash-separated menu path; the last segment is the item's name.</summary>
    public string Path { get; }

    /// <summary>Sort order within the menu.</summary>
    public int Order { get; set; }

    /// <summary>
    /// The method is a <c>static bool</c> validator for the item of the same
    /// path: the item is disabled while it returns false. The editor asks
    /// again when the selection or the play state changes and after any
    /// menu command runs.
    /// </summary>
    public bool Validate { get; set; }

    /// <summary>A chord that runs the item anywhere in the editor, as in <c>Ctrl+Shift+B</c>.</summary>
    public string? Shortcut { get; set; }
}

/// <summary>
/// Declares a static method as the command <see cref="Id"/> and binds
/// <see cref="Shortcut"/> to it. With a <see cref="Context"/> window type the
/// chord runs the command only while a window of that type has focus.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class ShortcutAttribute : Attribute
{
    public ShortcutAttribute(string id, string shortcut)
    {
        Id = id;
        Shortcut = shortcut;
    }

    /// <summary>The command id.</summary>
    public string Id { get; }

    /// <summary>The chord, as in <c>Ctrl+Shift+B</c>, <c>F5</c> or <c>Tab</c>.</summary>
    public string Shortcut { get; }

    /// <summary>An <see cref="EditorWindow"/> subclass the chord is limited to.</summary>
    public Type? Context { get; set; }
}

/// <summary>The code and play-mode lifecycle points a static hook can run at.</summary>
public enum EditorHook
{
    CodeDeinitializing,
    CodeUnloading,
    CodeLoaded,
    CodeInitializing,
    ExitingEditMode,
    ExitingPlayMode,
    EnteringEditMode,
}

/// <summary>Names the generated declaration source of an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[AttributeUsage(AttributeTargets.Assembly, AllowMultiple = false)]
public sealed class EditorDeclarationTableAttribute : Attribute
{
    public EditorDeclarationTableAttribute(Type source) => Source = source;

    public Type Source { get; }
}

/// <summary>Base of the class the source generator emits for an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public abstract class EditorDeclarationSource
{
    public abstract void Declare(EditorDeclarationTable table);
}

/// <summary>
/// The editor extensions one assembly declares, filled by its generated
/// <see cref="EditorDeclarationSource"/>. Filling the table creates delegates
/// only, so reading an assembly's declarations runs none of its code.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class EditorDeclarationTable
{
    private readonly List<EditorHookEntry> hooks = new();
    private readonly List<EditorCommandEntry> commands = new();
    private readonly List<MenuItemDescriptor> menuItems = new();
    private readonly List<EditorMenuValidatorEntry> validators = new();
    private readonly List<EditorShortcutEntry> shortcuts = new();
    private readonly List<AssetActionDescriptor> assetActions = new();
    private readonly List<NodeCreationDescriptor> nodeCreations = new();
    private readonly List<EditorWindowEntry> windows = new();
    private readonly HashSet<string> windowUpdates = new(StringComparer.Ordinal);
    private readonly List<GizmoDrawerEntry> gizmos = new();
    private readonly List<Action> overlays = new();
    private readonly List<SettingsPageEntry> settingsPages = new();
    private readonly List<EditorToolEntry> tools = new();
    private readonly List<AssetImporterEntry> importers = new();
    private readonly List<ComponentEditorEntry> componentEditors = new();
    private readonly List<FieldDrawerEntry> fieldDrawers = new();
    private readonly List<EditorBuildProcessorEntry> buildProcessors = new();
    private readonly List<EditorAssetPostprocessorEntry> assetPostprocessors = new();
    private readonly List<Agentic.AgenticToolEntry> agenticTools = new();
    internal IReadOnlyList<Agentic.AgenticToolEntry> AgenticTools => agenticTools;

    public void AgenticTool<TArguments, TResult>(string name, string description,
        Agentic.AgenticToolKind kind, Func<TArguments, TResult> invoke) =>
        agenticTools.Add(Agentic.AgenticToolEntry.Create(name, description, kind, invoke));

    public void AgenticAction<TArguments>(string name, string description,
        Agentic.AgenticToolKind kind, Action<TArguments> invoke) =>
        agenticTools.Add(Agentic.AgenticToolEntry.Create<TArguments, object?>(name, description, kind,
            arguments => { invoke(arguments); return null; }, returnsVoid: true));

    private readonly bool engine;
    private readonly IReadOnlySet<string>? enginePackages;

    private EditorDeclarationTable(bool engine, IReadOnlySet<string>? enginePackages)
    {
        this.engine = engine;
        this.enginePackages = enginePackages;
    }

    /// <summary>
    /// Whether the open project enables the engine packages that own a
    /// declaration: <paramref name="requirement"/> lists clauses separated by
    /// <c>,</c>, each satisfied by any one of its <c>|</c>-separated packages.
    /// A table read without a package set admits every declaration.
    /// </summary>
    public bool Admits(string requirement) =>
        enginePackages is null
        || requirement.Split(',').All(clause => clause.Split('|').Any(enginePackages.Contains));

    internal IReadOnlyList<EditorHookEntry> Hooks => hooks;

    internal IReadOnlyList<EditorWindowEntry> Windows => windows;
    internal IReadOnlySet<string> UpdatingWindows => windowUpdates;

    internal IReadOnlyList<GizmoDrawerEntry> Gizmos => gizmos;

    internal IReadOnlyList<SettingsPageEntry> SettingsPages => settingsPages;

    internal IReadOnlyList<EditorToolEntry> Tools => tools;

    internal IReadOnlyList<AssetImporterEntry> Importers => importers;

    internal IReadOnlyList<ComponentEditorEntry> ComponentEditors => componentEditors;

    internal IReadOnlyList<FieldDrawerEntry> FieldDrawers => fieldDrawers;

    internal IReadOnlyList<EditorMenuValidatorEntry> Validators => validators;

    internal IReadOnlyList<EditorBuildProcessorEntry> BuildProcessors => buildProcessors;

    internal IReadOnlyList<EditorAssetPostprocessorEntry> AssetPostprocessors => assetPostprocessors;

    /// <summary>The shortcuts limited to a window, registered once the windows are.</summary>
    internal IEnumerable<EditorShortcutEntry> WindowShortcuts => shortcuts.Where(entry => entry.Context is not null);

    public void Hook(EditorHook hook, string typeName, string methodName, int order, Action run) =>
        hooks.Add(new EditorHookEntry(hook, typeName, methodName, order, run));

    public void Command(string id, string displayName, string category, string description, Action run) =>
        commands.Add(new EditorCommandEntry(new CommandDescriptor(id, displayName, category, description), run));

    public void MenuItem(string path, string commandId, int order) =>
        menuItems.Add(new MenuItemDescriptor(path, commandId, order));

    /// <summary>A <c>[MenuItem(Validate = true)]</c> method: <paramref name="commandId"/> is disabled while it returns false.</summary>
    public void MenuValidator(string commandId, Func<bool> validate) =>
        validators.Add(new EditorMenuValidatorEntry(commandId, validate));

    /// <summary>A chord bound to <paramref name="commandId"/>, limited to windows of type <paramref name="context"/> when given.</summary>
    public void Shortcut(string commandId, string shortcut, Type? context) =>
        shortcuts.Add(new EditorShortcutEntry(commandId, shortcut, context));

    /// <summary>An <c>[MenuItem("Assets/...")]</c>: an action on any asset that runs <paramref name="commandId"/>.</summary>
    public void AssetAction(string commandId, string menuPath, string displayName, int order) =>
        assetActions.Add(new AssetActionDescriptor(
            commandId,
            menuPath,
            displayName,
            Array.Empty<string>(),
            "document",
            order,
            commandId));

    /// <summary>An <c>[MenuItem("Create/...")]</c>: a create-menu entry that runs <paramref name="commandId"/>.</summary>
    public void NodeCreation(string commandId, string menuPath, string displayName, int order) =>
        nodeCreations.Add(new NodeCreationDescriptor(
            commandId,
            menuPath,
            displayName,
            NodeDimension.General,
            Array.Empty<ComponentTypeRef>(),
            "document",
            order,
            NodeCreationPlacement.None,
            commandId));

    /// <summary>
    /// An <see cref="EditorWindow"/> subclass. A reload keeps its public and
    /// <c>[SerializeField]</c> instance fields that are not <c>[NonSerialized]</c>
    /// as the value tree its generated tree codec writes; a tree that fails to
    /// read leaves the window as it was. <paramref name="create"/> is null when
    /// the window has no parameterless constructor the generated code can call.
    /// </summary>
    public void Window<TWindow>(Func<TWindow>? create, EditorWindowDescriptor? descriptor = null)
        where TWindow : EditorWindow =>
        windows.Add(new EditorWindowEntry(
            typeof(TWindow),
            create,
            static window => TreeSerializer.Write((TWindow)window),
            static (window, payload) =>
            {
                var target = (TWindow)window;
                byte[] before = TreeSerializer.Write(target);
                try
                {
                    TreeSerializer.ReadInto(ref target, payload, TreeLoadMode.Strict);
                }
                catch
                {
                    TreeSerializer.ReadInto(ref target, before, TreeLoadMode.Strict);
                    throw;
                }
            },
            descriptor));

    /// <summary>A window type with a generated, possibly inherited, OnUpdate override.</summary>
    public void WindowUpdates(string typeName) => windowUpdates.Add(typeName);

    /// <summary>
    /// A <c>[DrawGizmo]</c> method: it draws for the nodes carrying the script
    /// <paramref name="component"/> names, in the states <paramref name="type"/> names.
    /// </summary>
    public void Gizmo<T>(
        string component,
        string typeName,
        string methodName,
        GizmoType type,
        Action<GizmoTarget<T>, GizmoType> draw)
        where T : AcaciaScript =>
        gizmos.Add(new GizmoDrawerEntry(component, typeName, methodName, type, GizmoDrawers.Bind(draw)));

    /// <summary>A <c>[DrawGizmo]</c> method the generated code cannot name directly, bound by name.</summary>
    public static Action<GizmoTarget<T>, GizmoType> StaticGizmo<T>(Type type, string methodName)
        where T : AcaciaScript
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(GizmoTarget<T>), typeof(GizmoType) })
            ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<GizmoTarget<T>, GizmoType>>();
    }

    public void Overlay<TOverlay>(string id, string title, bool defaultDisplay, Func<TOverlay> create)
        where TOverlay : EditorOverlay =>
        overlays.Add(() => EditorOverlayRegistry.Register(new EditorOverlayDescriptor(id, title, defaultDisplay), create));

    public void SettingsPage<TPage>(string path, SettingsScope scope, string[] keywords, Func<TPage> create)
        where TPage : SettingsPage =>
        settingsPages.Add(new SettingsPageEntry(new SettingsPageDescriptor(path, scope, keywords), create));

    /// <summary>An <see cref="EditorTool"/> subclass declared with <see cref="EditorToolAttribute"/>.</summary>
    public void Tool(EditorToolDescriptor descriptor, Func<EditorTool> create) =>
        tools.Add(new EditorToolEntry(descriptor with { Engine = engine }, create));

    public void Importer(AssetImporterDescriptor descriptor, Func<AssetImporter> create) =>
        importers.Add(new AssetImporterEntry(descriptor, create));

    /// <summary>The <c>ComponentEditor&lt;T&gt;</c> for the component with descriptor key <paramref name="componentType"/>.</summary>
    public void ComponentEditor(string componentType, string editorType, Func<Inspection.ComponentEditor> create) =>
        componentEditors.Add(new ComponentEditorEntry(componentType, editorType, create));

    /// <summary>The <c>FieldDrawer</c> for the inspector attribute with descriptor key <paramref name="attribute"/>.</summary>
    public void FieldDrawer(string attribute, string drawerType, Func<Inspection.FieldDrawer> create) =>
        fieldDrawers.Add(new FieldDrawerEntry(attribute, drawerType, create));

    /// <summary>
    /// A <see cref="Acacia.Editor.Build.BuildProcessor"/> subclass, its <c>[ExecutionOrder]</c>
    /// and a factory that creates it for each build.
    /// </summary>
    public void BuildProcessor(Type processorType, int order, Func<BuildProcessor> create) =>
        buildProcessors.Add(new EditorBuildProcessorEntry(processorType, order, create));

    /// <summary>
    /// An <see cref="Acacia.Editor.Assets.AssetPostprocessor"/> subclass, its
    /// <c>[ExecutionOrder]</c> and a factory that creates it for each import.
    /// </summary>
    public void AssetPostprocessor(Type postprocessorType, int order, Func<AssetPostprocessor> create) =>
        assetPostprocessors.Add(new EditorAssetPostprocessorEntry(postprocessorType, order, create));

    /// <summary>A static method the generated code cannot name directly, bound by name.</summary>
    public static Action StaticAction(Type type, string methodName) =>
        StaticMethod(type, methodName).CreateDelegate<Action>();

    /// <summary>A static validator the generated code cannot name directly, bound by name.</summary>
    public static Func<bool> StaticPredicate(Type type, string methodName) =>
        StaticMethod(type, methodName).CreateDelegate<Func<bool>>();

    private static MethodInfo StaticMethod(Type type, string methodName) =>
        type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            Type.EmptyTypes)
        ?? throw new MissingMethodException(type.FullName, methodName);

    /// <summary>
    /// The table <paramref name="assembly"/>'s generator emitted, or null when
    /// it declares nothing. With <paramref name="enginePackages"/>, the
    /// declarations other engine packages own are left out; null keeps them all.
    /// </summary>
    internal static EditorDeclarationTable? Read(Assembly assembly, IReadOnlySet<string>? enginePackages)
    {
        var attribute = assembly.GetCustomAttribute<EditorDeclarationTableAttribute>();
        if (attribute is null)
        {
            return null;
        }

        if (Activator.CreateInstance(attribute.Source) is not EditorDeclarationSource source)
        {
            throw new InvalidOperationException(
                $"Editor declaration source '{attribute.Source.FullName}' does not derive from EditorDeclarationSource.");
        }

        var table = new EditorDeclarationTable(assembly == typeof(EditorDeclarationTable).Assembly, enginePackages);
        source.Declare(table);
        return table;
    }

    /// <summary>
    /// Register the table's commands, menu items, tools, overlays, asset
    /// actions, create-menu entries and editor-wide shortcuts with the
    /// session's registries.
    /// </summary>
    internal void Register()
    {
        foreach (var window in windows.Where(entry => entry.Descriptor is not null))
        {
            EditorWindowRegistry.Register(window.WindowType, window.Descriptor!, window.Create
                ?? throw new InvalidOperationException($"Declared window '{window.WindowType.FullName}' has no factory."));
        }

        foreach (var command in commands)
        {
            var run = command.Run;
            EditorCommands.Register(command.Descriptor, _ => run());
        }

        foreach (var item in menuItems)
        {
            EditorCommands.RegisterMenuItem(item);
        }

        foreach (var tool in tools)
        {
            EditorTools.Register(tool.Descriptor);
        }

        foreach (var register in overlays)
        {
            register();
        }

        foreach (var action in assetActions)
        {
            var commandId = action.Id;
            AssetActionRegistry.Register(action, _ => EditorCommands.Execute(commandId));
        }

        foreach (var entry in nodeCreations)
        {
            EditorCreateMenu.Register(entry);
        }

        foreach (var shortcut in shortcuts.Where(entry => entry.Context is null))
        {
            EditorCommands.RegisterShortcut(new ShortcutBinding(shortcut.CommandId, shortcut.Shortcut));
        }
    }
}

internal sealed record EditorHookEntry(EditorHook Hook, string TypeName, string MethodName, int Order, Action Run);

internal sealed record EditorCommandEntry(CommandDescriptor Descriptor, Action Run);

internal sealed record EditorMenuValidatorEntry(string CommandId, Func<bool> Validate);

internal sealed record EditorShortcutEntry(string CommandId, string Shortcut, Type? Context);

// Capture and Restore are the window's tree codec; their delegates belong to one plugin load.
internal sealed record EditorWindowEntry(
    Type WindowType,
    Func<EditorWindow>? Create,
    Func<EditorWindow, byte[]> Capture,
    Action<EditorWindow, byte[]> Restore,
    EditorWindowDescriptor? Descriptor);

internal sealed record SettingsPageEntry(SettingsPageDescriptor Descriptor, Func<SettingsPage> Create);

internal sealed record ComponentEditorEntry(
    string ComponentType,
    string EditorType,
    Func<Inspection.ComponentEditor> Create);

internal sealed record FieldDrawerEntry(
    string Attribute,
    string DrawerType,
    Func<Inspection.FieldDrawer> Create);
