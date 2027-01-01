using System.ComponentModel;
using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Build;
using Acacia.Editor.Graphs;
using Acacia.Editor.Routes;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Window;

namespace Acacia.Editor.CompilerServices;

/// <summary>
/// The editor extensions one assembly declares, filled by its generated
/// <see cref="EditorDeclarationSource"/>. Filling the table creates delegates
/// only, so reading an assembly's declarations runs none of its code.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class EditorDeclarationTable
{
    private readonly List<EditorHookEntry> _hooks = new();
    private readonly List<EditorCommandEntry> _commands = new();
    private readonly List<MenuItemDescriptor> _menuItems = new();
    private readonly List<EditorMenuValidatorEntry> _validators = new();
    private readonly List<EditorShortcutEntry> _shortcuts = new();
    private readonly List<EditorAssetActionEntry> _assetActions = new();
    private readonly List<NodeCreationDescriptor> _nodeCreations = new();
    private readonly List<EditorWindowEntry> _windows = new();
    private readonly HashSet<string> _windowUpdates = new(StringComparer.Ordinal);
    private readonly List<GizmoDrawerEntry> _gizmos = new();
    private readonly List<Action> _overlays = new();
    private readonly List<SettingsPageEntry> _settingsPages = new();
    private readonly List<EditorToolEntry> _tools = new();
    private readonly List<AssetImporterEntry> _importers = new();
    private readonly List<ComponentEditorEntry> _componentEditors = new();
    private readonly List<FieldDrawerEntry> _fieldDrawers = new();
    private readonly List<EditorBuildProcessorEntry> _buildProcessors = new();
    private readonly List<EditorAssetPostprocessorEntry> _assetPostprocessors = new();
    private readonly List<GraphSchemaEntry> _graphSchemas = new();
    private readonly List<GraphLiveAdapterEntry> _graphLiveAdapters = new();
    private readonly List<GraphNodePreviewProviderEntry> _graphNodePreviewProviders = new();
    private readonly List<RouteEntry> _routes = new();
    internal IReadOnlyList<RouteEntry> Routes => _routes;

    public void Route<TArguments, TResult>(
        string name,
        string description,
        RouteScope scope,
        RouteKind kind,
        bool agent,
        Func<TArguments, CancellationToken, ValueTask<TResult>> invoke,
        bool returnsVoid = false
    ) => _routes.Add(RouteEntry.Create(name, description, scope, kind, agent, invoke, returnsVoid));

    private readonly bool _engine;
    private readonly IReadOnlySet<string>? _enginePackages;

    private EditorDeclarationTable(bool engine, IReadOnlySet<string>? enginePackages)
    {
        _engine = engine;
        _enginePackages = enginePackages;
    }

    /// <summary>
    /// Whether the open project enables the engine packages that own a
    /// declaration: <paramref name="requirement"/> lists clauses separated by
    /// <c>,</c>, each satisfied by any one of its <c>|</c>-separated packages.
    /// A table read without a package set admits every declaration.
    /// </summary>
    public bool Admits(string requirement) =>
        _enginePackages is null
        || requirement.Split(',').All(clause => clause.Split('|').Any(_enginePackages.Contains));

    internal IReadOnlyList<EditorHookEntry> Hooks => _hooks;

    internal IReadOnlyList<EditorWindowEntry> Windows => _windows;
    internal IReadOnlySet<string> UpdatingWindows => _windowUpdates;

    internal IReadOnlyList<GizmoDrawerEntry> Gizmos => _gizmos;

    internal IReadOnlyList<SettingsPageEntry> SettingsPages => _settingsPages;

    internal IReadOnlyList<EditorToolEntry> Tools => _tools;

    internal IReadOnlyList<AssetImporterEntry> Importers => _importers;

    internal IReadOnlyList<ComponentEditorEntry> ComponentEditors => _componentEditors;

    internal IReadOnlyList<FieldDrawerEntry> FieldDrawers => _fieldDrawers;

    internal IReadOnlyList<EditorMenuValidatorEntry> Validators => _validators;

    internal IReadOnlyList<EditorBuildProcessorEntry> BuildProcessors => _buildProcessors;

    internal IReadOnlyList<EditorAssetPostprocessorEntry> AssetPostprocessors => _assetPostprocessors;

    internal IReadOnlyList<GraphSchemaEntry> GraphSchemas => _graphSchemas;

    internal IReadOnlyList<GraphLiveAdapterEntry> GraphLiveAdapters => _graphLiveAdapters;

    internal IReadOnlyList<GraphNodePreviewProviderEntry> GraphNodePreviewProviders => _graphNodePreviewProviders;

    /// <summary>The shortcuts limited to a window, registered once the windows are.</summary>
    internal IEnumerable<EditorShortcutEntry> WindowShortcuts => _shortcuts.Where(entry => entry.Context is not null);

    public void Hook(EditorHook hook, string typeName, string methodName, int order, Action run) =>
        _hooks.Add(new EditorHookEntry(hook, typeName, methodName, order, run));

    public void Hook(EditorHook hook, string typeName, string methodName, int order, Action<CodeLoadReason> run)
    {
        if (hook is not (EditorHook.CodeLoaded or EditorHook.CodeInitializing))
        {
            throw new ArgumentException($"{hook} does not accept a {nameof(CodeLoadReason)}.", nameof(hook));
        }

        _hooks.Add(new EditorHookEntry(hook, typeName, methodName, order, null, RunLoad: run));
    }

    public void Hook(EditorHook hook, string typeName, string methodName, int order, Action<CodeUnloadReason> run)
    {
        if (hook is not (EditorHook.CodeDeinitializing or EditorHook.CodeUnloading))
        {
            throw new ArgumentException($"{hook} does not accept a {nameof(CodeUnloadReason)}.", nameof(hook));
        }

        _hooks.Add(new EditorHookEntry(hook, typeName, methodName, order, null, RunUnload: run));
    }

    public void Command(string id, string displayName, string category, string description, Action run) =>
        _commands.Add(new EditorCommandEntry(new CommandDescriptor(id, displayName, category, description), run));

    public void MenuItem(string path, string commandId, int order) =>
        _menuItems.Add(new MenuItemDescriptor(path, commandId, order));

    /// <summary>
    /// A <c>[MenuItem(Validate = true)]</c> method: <paramref name="commandId"/> is disabled while it returns false.
    /// </summary>
    public void MenuValidator(string commandId, Func<bool> validate) =>
        _validators.Add(new EditorMenuValidatorEntry(commandId, validate));

    /// <summary>
    /// A chord bound to <paramref name="commandId"/>, limited to windows of type <paramref name="context"/> when given.
    /// </summary>
    public void Shortcut(string commandId, string shortcut, Type? context) =>
        _shortcuts.Add(new EditorShortcutEntry(commandId, shortcut, context));

    /// <summary>
    /// An <c>[MenuItem("Assets/...")]</c>: an action on matching assets that runs <paramref name="handler"/>
    /// or <paramref name="commandId"/>.
    /// </summary>
    public void AssetAction(
        string commandId,
        string menuPath,
        string displayName,
        int order,
        string[]? extensions = null,
        Action<AssetActionContext>? handler = null
    ) =>
        _assetActions.Add(
            new EditorAssetActionEntry(
                new AssetActionDescriptor(
                    commandId,
                    menuPath,
                    displayName,
                    extensions ?? Array.Empty<string>(),
                    "document",
                    order,
                    commandId
                ),
                handler
            )
        );

    /// <summary>
    /// An <c>[MenuItem("Create/...")]</c>: a create-menu entry that runs <paramref name="commandId"/>.
    /// </summary>
    public void NodeCreation(string commandId, string menuPath, string displayName, int order) =>
        _nodeCreations.Add(
            new NodeCreationDescriptor(
                commandId,
                menuPath,
                displayName,
                NodeDimension.General,
                Array.Empty<ComponentTypeRef>(),
                "document",
                order,
                CommandId: commandId
            )
        );

    /// <summary>
    /// An <see cref="EditorWindow"/> subclass. A reload keeps its public and
    /// <c>[SerializeField]</c> instance fields that are not <c>[NonSerialized]</c>
    /// as the value tree its generated tree codec writes; a tree that fails to
    /// read leaves the window as it was. <paramref name="create"/> is null when
    /// the window has no parameterless constructor the generated code can call.
    /// </summary>
    public void Window<TWindow>(Func<TWindow>? create, EditorWindowDescriptor? descriptor = null)
        where TWindow : EditorWindow =>
        _windows.Add(
            new EditorWindowEntry(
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
                descriptor
            )
        );

    /// <summary>A window type with a generated, possibly inherited, OnUpdate override.</summary>
    public void WindowUpdates(string typeName) => _windowUpdates.Add(typeName);

    /// <summary>
    /// A descriptor-targeted <c>[DrawGizmo]</c> method: it draws for the nodes carrying the
    /// component or script <paramref name="component"/> names, in the states <paramref name="type"/> names.
    /// </summary>
    public void Gizmo(
        string component,
        string typeName,
        string methodName,
        GizmoType type,
        Action<GizmoTarget, GizmoType> draw
    ) => _gizmos.Add(new GizmoDrawerEntry(component, typeName, methodName, type, GizmoDrawers.Bind(draw)));

    /// <summary>A descriptor-targeted <c>[DrawGizmo]</c> method the generated code cannot name directly.</summary>
    public static Action<GizmoTarget, GizmoType> StaticGizmo(Type type, string methodName)
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(GizmoTarget), typeof(GizmoType) }
        ) ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<GizmoTarget, GizmoType>>();
    }

    /// <summary>
    /// A <c>[DrawGizmo]</c> method: it draws for the nodes carrying the script
    /// <paramref name="component"/> names, in the states <paramref name="type"/> names.
    /// </summary>
    public void Gizmo<T>(
        string component,
        string typeName,
        string methodName,
        GizmoType type,
        Action<GizmoTarget<T>, GizmoType> draw
    )
        where T : AcaciaScript =>
        _gizmos.Add(new GizmoDrawerEntry(component, typeName, methodName, type, GizmoDrawers.Bind(draw)));

    /// <summary>A <c>[DrawGizmo]</c> method the generated code cannot name directly, bound by name.</summary>
    public static Action<GizmoTarget<T>, GizmoType> StaticGizmo<T>(Type type, string methodName)
        where T : AcaciaScript
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(GizmoTarget<T>), typeof(GizmoType) }
        ) ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<GizmoTarget<T>, GizmoType>>();
    }

    public void Overlay<TOverlay>(string id, string displayName, bool defaultDisplay, Func<TOverlay> create)
        where TOverlay : EditorOverlay =>
        _overlays.Add(() =>
            EditorOverlayRegistry.Register(new EditorOverlayDescriptor(id, displayName, defaultDisplay), create)
        );

    public void SettingsPage<TPage>(string path, SettingsScope scope, string[] keywords, Func<TPage> create)
        where TPage : SettingsPage =>
        _settingsPages.Add(new SettingsPageEntry(new SettingsPageDescriptor(path, scope, keywords), create));

    /// <summary>An <see cref="EditorTool"/> subclass declared with <see cref="EditorToolAttribute"/>.</summary>
    public void Tool(EditorToolDescriptor descriptor, Func<EditorTool> create) =>
        _tools.Add(new EditorToolEntry(descriptor with { Engine = _engine }, create));

    /// <summary>
    /// An <see cref="AssetImporter"/> subclass declared with <see cref="AssetImporterAttribute"/>,
    /// its settings schema JSON (when it declares setting fields) and its tree codec delegates.
    /// </summary>
    public void Importer<TImporter>(
        AssetImporterDescriptor descriptor,
        Func<TImporter> create,
        string? settingsSchemaJson = null
    )
        where TImporter : AssetImporter =>
        _importers.Add(
            new AssetImporterEntry(
                descriptor,
                create,
                settingsSchemaJson,
                static importer => TreeSerializer.WriteTable((TImporter)importer),
                static (importer, table) =>
                {
                    var target = (TImporter)importer;
                    TreeSerializer.ReadInto(ref target, table, TreeLoadMode.Strict);
                }
            )
        );

    /// <summary>
    /// The <c>ComponentEditor&lt;T&gt;</c> for the component with descriptor key <paramref name="componentType"/>.
    /// </summary>
    public void ComponentEditor(
        string componentType,
        string editorType,
        Func<Inspection.ComponentEditor> create,
        bool supportsMultiEdit = false
    ) => _componentEditors.Add(new ComponentEditorEntry(componentType, editorType, create, supportsMultiEdit));

    /// <summary>
    /// The <c>FieldDrawer</c> for the inspector attribute with descriptor key <paramref name="attribute"/>.
    /// </summary>
    public void FieldDrawer(
        string attribute,
        string drawerType,
        Func<Inspection.FieldDrawer> create,
        bool supportsMultiEdit = false
    ) => _fieldDrawers.Add(new FieldDrawerEntry(attribute, drawerType, create, supportsMultiEdit));

    /// <summary>
    /// A <see cref="Acacia.Editor.Build.BuildProcessor"/> subclass, its <c>[ExecutionOrder]</c>
    /// and a factory that creates it for each build.
    /// </summary>
    public void BuildProcessor(Type processorType, int order, Func<BuildProcessor> create) =>
        _buildProcessors.Add(new EditorBuildProcessorEntry(processorType, order, create));

    /// <summary>
    /// An <see cref="Acacia.Editor.Assets.AssetPostprocessor"/> subclass, its
    /// <c>[ExecutionOrder]</c> and a factory that creates it for each import.
    /// </summary>
    public void AssetPostprocessor(Type postprocessorType, int order, Func<AssetPostprocessor> create) =>
        _assetPostprocessors.Add(new EditorAssetPostprocessorEntry(postprocessorType, order, create));

    /// <summary>A <see cref="GraphSchemaProvider"/> declared with <see cref="GraphSchemaAttribute"/>.</summary>
    public void GraphSchema(string domain, Func<GraphSchemaProvider> create) =>
        _graphSchemas.Add(new GraphSchemaEntry(domain, create));

    /// <summary>A <see cref="GraphLiveAdapter"/> declared with <see cref="GraphLiveAdapterAttribute"/>.</summary>
    public void GraphLiveAdapter(string domain, Func<GraphLiveAdapter> create) =>
        _graphLiveAdapters.Add(new GraphLiveAdapterEntry(domain, create));

    /// <summary>
    /// A <see cref="GraphNodePreviewProvider"/> declared with <see cref="GraphNodePreviewProviderAttribute"/>.
    /// </summary>
    public void GraphNodePreviewProvider(string domain, Func<GraphNodePreviewProvider> create) =>
        _graphNodePreviewProviders.Add(new GraphNodePreviewProviderEntry(domain, create));

    /// <summary>A static method the generated code cannot name directly, bound by name.</summary>
    public static Action StaticAction(Type type, string methodName) =>
        StaticMethod(type, methodName).CreateDelegate<Action>();

    /// <summary>A static load hook taking <see cref="CodeLoadReason"/> bound by name.</summary>
    public static Action<CodeLoadReason> StaticLoadHook(Type type, string methodName)
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(CodeLoadReason) }
        ) ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<CodeLoadReason>>();
    }

    /// <summary>A static unload hook taking <see cref="CodeUnloadReason"/> bound by name.</summary>
    public static Action<CodeUnloadReason> StaticUnloadHook(Type type, string methodName)
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(CodeUnloadReason) }
        ) ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<CodeUnloadReason>>();
    }

    /// <summary>A static validator the generated code cannot name directly, bound by name.</summary>
    public static Func<bool> StaticPredicate(Type type, string methodName) =>
        StaticMethod(type, methodName).CreateDelegate<Func<bool>>();

    /// <summary>A static asset-action method the generated code cannot name directly, bound by name.</summary>
    public static Action<AssetActionContext> StaticAssetAction(Type type, string methodName)
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            new[] { typeof(AssetActionContext) }
        ) ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action<AssetActionContext>>();
    }

    /// <summary>
    /// Fallback command delegate for an <c>Assets/</c> item that requires an <see cref="AssetActionContext"/>.
    /// </summary>
    public static Action MissingAssetActionContext(string commandId) =>
        () => throw new InvalidOperationException($"Asset action '{commandId}' requires a selected asset.");

    private static MethodInfo StaticMethod(Type type, string methodName) =>
        type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            Type.EmptyTypes
        ) ?? throw new MissingMethodException(type.FullName, methodName);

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
                $"Editor declaration source '{attribute.Source.FullName}' does not derive from EditorDeclarationSource."
            );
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
        foreach (var window in _windows.Where(entry => entry.Descriptor is not null))
        {
            EditorWindowRegistry.Register(
                window.WindowType,
                window.Descriptor!,
                window.Create
                    ?? throw new InvalidOperationException(
                        $"Declared window '{window.WindowType.FullName}' has no factory."
                    )
            );
        }

        foreach (var command in _commands)
        {
            var run = command.Run;
            EditorCommandRegistry.Register(command.Descriptor, _ => run());
        }

        foreach (var item in _menuItems)
        {
            EditorCommandRegistry.RegisterMenuItem(item);
        }

        foreach (var tool in _tools)
        {
            EditorToolRegistry.Register(tool.Descriptor);
        }

        foreach (var register in _overlays)
        {
            register();
        }

        foreach (var action in _assetActions)
        {
            var commandId = action.Descriptor.Id;
            Action<AssetActionContext> handler = action.Handler ?? (_ => EditorCommandRegistry.Execute(commandId));
            AssetActionRegistry.Register(action.Descriptor, handler);
        }

        foreach (var entry in _nodeCreations)
        {
            NodeCreationRegistry.Register(entry);
        }

        foreach (var shortcut in _shortcuts.Where(entry => entry.Context is null))
        {
            EditorCommandRegistry.RegisterShortcut(new ShortcutBinding(shortcut.CommandId, shortcut.Shortcut));
        }
    }

    private sealed record EditorAssetActionEntry(AssetActionDescriptor Descriptor, Action<AssetActionContext>? Handler);
}
