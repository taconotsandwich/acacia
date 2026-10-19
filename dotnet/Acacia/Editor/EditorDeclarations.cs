using System.ComponentModel;
using System.Reflection;
using Acacia.Editor.Assets;
using Acacia.Editor.Authoring;
using Acacia.Editor.Settings;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Engine;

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

/// <summary>Adds a static method to the editor menu at <see cref="Path"/>.</summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class MenuItemAttribute : Attribute
{
    public MenuItemAttribute(string path) => Path = path;

    /// <summary>Slash-separated menu path; the last segment is the item's name.</summary>
    public string Path { get; }

    /// <summary>Sort order within the menu.</summary>
    public int Order { get; set; }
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
    private readonly List<EditorWindowEntry> windows = new();
    private readonly List<GizmoDrawerEntry> gizmos = new();
    private readonly List<Action> overlays = new();
    private readonly List<SettingsPageEntry> settingsPages = new();
    private readonly List<EditorToolEntry> tools = new();
    private readonly List<AssetImporterEntry> importers = new();
    private readonly List<ComponentEditorEntry> componentEditors = new();

    private EditorDeclarationTable()
    {
    }

    internal IReadOnlyList<EditorHookEntry> Hooks => hooks;

    internal IReadOnlyList<EditorWindowEntry> Windows => windows;

    internal IReadOnlyList<GizmoDrawerEntry> Gizmos => gizmos;

    internal IReadOnlyList<SettingsPageEntry> SettingsPages => settingsPages;

    internal IReadOnlyList<EditorToolEntry> Tools => tools;

    internal IReadOnlyList<AssetImporterEntry> Importers => importers;

    internal IReadOnlyList<ComponentEditorEntry> ComponentEditors => componentEditors;

    public void Hook(EditorHook hook, string typeName, string methodName, int order, Action run) =>
        hooks.Add(new EditorHookEntry(hook, typeName, methodName, order, run));

    public void Command(string id, string displayName, string category, string description, Action run) =>
        commands.Add(new EditorCommandEntry(new CommandDescriptor(id, displayName, category, description), run));

    public void MenuItem(string path, string commandId, int order) =>
        menuItems.Add(new MenuItemDescriptor(path, commandId, order));

    /// <summary>
    /// An <see cref="EditorWindow"/> subclass and the fields a reload keeps:
    /// its public and <c>[SerializeField]</c> instance fields that are not
    /// <c>[NonSerialized]</c>. <paramref name="create"/> is null when the
    /// window has no parameterless constructor the generated code can call.
    /// </summary>
    public void Window(Type windowType, Func<EditorWindow>? create, EditorWindowField[] fields) =>
        windows.Add(new EditorWindowEntry(windowType, create, fields));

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
        tools.Add(new EditorToolEntry(descriptor, create));

    public void Importer(AssetImporterDescriptor descriptor, Func<AssetImporter> create) =>
        importers.Add(new AssetImporterEntry(descriptor, create));

    /// <summary>The <c>ComponentEditor&lt;T&gt;</c> for the component with descriptor key <paramref name="componentType"/>.</summary>
    public void ComponentEditor(string componentType, string editorType, Func<Inspection.ComponentEditor> create) =>
        componentEditors.Add(new ComponentEditorEntry(componentType, editorType, create));

    /// <summary>A static method the generated code cannot name directly, bound by name.</summary>
    public static Action StaticAction(Type type, string methodName)
    {
        var method = type.GetMethod(
            methodName,
            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly,
            Type.EmptyTypes)
            ?? throw new MissingMethodException(type.FullName, methodName);
        return method.CreateDelegate<Action>();
    }

    /// <summary>The table <paramref name="assembly"/>'s generator emitted, or null when it declares nothing.</summary>
    internal static EditorDeclarationTable? Read(Assembly assembly)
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

        var table = new EditorDeclarationTable();
        source.Declare(table);
        return table;
    }

    /// <summary>Register the table's commands, menu items, tools and overlays with the session's registries.</summary>
    internal void Register()
    {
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
    }
}

internal sealed record EditorHookEntry(EditorHook Hook, string TypeName, string MethodName, int Order, Action Run);

internal sealed record EditorCommandEntry(CommandDescriptor Descriptor, Action Run);

internal sealed record EditorWindowEntry(Type WindowType, Func<EditorWindow>? Create, IReadOnlyList<EditorWindowField> Fields);

/// <summary>One window field a reload keeps, bound by its declaring type and name.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class EditorWindowField
{
    public EditorWindowField(Type declaringType, string name)
    {
        Field = declaringType.GetField(
            name,
            BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly)
            ?? throw new MissingFieldException(declaringType.FullName, name);
        Key = declaringType.FullName + ":" + name;
    }

    internal FieldInfo Field { get; }

    /// <summary>The name a captured value is matched by in the reloaded type.</summary>
    internal string Key { get; }
}
internal sealed record SettingsPageEntry(SettingsPageDescriptor Descriptor, Func<SettingsPage> Create);

internal sealed record ComponentEditorEntry(
    string ComponentType,
    string EditorType,
    Func<Inspection.ComponentEditor> Create);
