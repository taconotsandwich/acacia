namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    // The slice of Acacia.Editor the generated table is written against. Its
    // table records every call, so a test can run the generated Declare and
    // read back exactly what the assembly declared.
    private const string FakeEditorSource = """
        #nullable enable
        using System;
        using System.Collections.Generic;
        using System.Linq;
        using System.Reflection;

        namespace Acacia.Editor
        {
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnCodeDeinitializingAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnCodeUnloadingAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnCodeLoadedAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnCodeInitializingAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnExitingEditModeAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnExitingPlayModeAttribute : Attribute { }
            [AttributeUsage(AttributeTargets.Method)] public sealed class OnEnteringEditModeAttribute : Attribute { }

            public enum CodeLoadReason { Initial, Reload }

            public enum CodeUnloadReason { Reload, Shutdown }

            public readonly struct ComponentTypeRef
            {
                public ComponentTypeRef(string stableId, string displayName)
                {
                    StableId = stableId;
                    DisplayName = displayName;
                }
                public string StableId { get; }
                public string DisplayName { get; }
            }
        }

        namespace Acacia.Editor.CompilerServices
        {
            public enum EditorHook
            {
                CodeDeinitializing, CodeUnloading, CodeLoaded, CodeInitializing,
                ExitingEditMode, ExitingPlayMode, EnteringEditMode,
            }

            [AttributeUsage(AttributeTargets.Assembly)]
            public sealed class EditorDeclarationTableAttribute : Attribute
            {
                public EditorDeclarationTableAttribute(Type source) { Source = source; }
                public Type Source { get; }
            }

            public abstract class EditorDeclarationSource
            {
                public abstract void Declare(EditorDeclarationTable table);
            }

            public sealed class EditorDeclarationTable
            {
                public readonly List<string> Entries = new List<string>();
                public readonly List<Action> Runs = new List<Action>();
                public readonly List<Action<CodeLoadReason>> LoadHooks = new List<Action<CodeLoadReason>>();
                public readonly List<Action<CodeUnloadReason>> UnloadHooks = new List<Action<CodeUnloadReason>>();
                public readonly List<Func<bool>> Validators = new List<Func<bool>>();
                public readonly List<Action<Acacia.Editor.Authoring.AssetActionContext>> AssetActions =
                    new List<Action<Acacia.Editor.Authoring.AssetActionContext>>();

                public void WindowUpdates(string typeName) => Entries.Add($"updates {typeName}");

                public void Hook(EditorHook hook, string typeName, string methodName, int order, Action run)
                {
                    Entries.Add($"hook {hook} {typeName} {methodName} {order}");
                    Runs.Add(run);
                }

                public void Hook(
                    EditorHook hook,
                    string typeName,
                    string methodName,
                    int order,
                    Action<CodeLoadReason> run)
                {
                    Entries.Add($"hook {hook} {typeName} {methodName} {order} load");
                    LoadHooks.Add(run);
                }

                public void Hook(
                    EditorHook hook,
                    string typeName,
                    string methodName,
                    int order,
                    Action<CodeUnloadReason> run)
                {
                    Entries.Add($"hook {hook} {typeName} {methodName} {order} unload");
                    UnloadHooks.Add(run);
                }

                public static Action<CodeLoadReason> StaticLoadHook(Type type, string methodName) =>
                    (Action<CodeLoadReason>)Delegate.CreateDelegate(
                        typeof(Action<CodeLoadReason>),
                        type.GetMethod(
                            methodName,
                            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic,
                            new[] { typeof(CodeLoadReason) })!);

                public static Action<CodeUnloadReason> StaticUnloadHook(Type type, string methodName) =>
                    (Action<CodeUnloadReason>)Delegate.CreateDelegate(
                        typeof(Action<CodeUnloadReason>),
                        type.GetMethod(
                            methodName,
                            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic,
                            new[] { typeof(CodeUnloadReason) })!);

                public void Command(string id, string displayName, string category, string description, Action run)
                {
                    Entries.Add($"command {id}|{displayName}|{category}|{description}");
                    Runs.Add(run);
                }

                public void MenuItem(string path, string commandId, int order) =>
                    Entries.Add($"menu {path}|{commandId}|{order}");

                public void MenuValidator(string commandId, Func<bool> validate)
                {
                    Entries.Add($"validator {commandId}");
                    Validators.Add(validate);
                }

                public void Shortcut(string commandId, string shortcut, Type? context) =>
                    Entries.Add($"shortcut {commandId}|{shortcut}|{context?.FullName}");

                public void AssetAction(
                    string commandId,
                    string menuPath,
                    string displayName,
                    int order,
                    string[]? extensions = null,
                    Action<Acacia.Editor.Authoring.AssetActionContext>? handler = null)
                {
                    string ext = extensions is { Length: > 0 } ? "|" + string.Join(",", extensions) : string.Empty;
                    Entries.Add($"asset {commandId}|{menuPath}|{displayName}|{order}{ext}");
                    if (handler is not null)
                        AssetActions.Add(handler);
                }

                public static Action<Acacia.Editor.Authoring.AssetActionContext> StaticAssetAction(
                    Type type,
                    string methodName) =>
                    (Action<Acacia.Editor.Authoring.AssetActionContext>)Delegate.CreateDelegate(
                        typeof(Action<Acacia.Editor.Authoring.AssetActionContext>),
                        type.GetMethod(
                            methodName,
                            BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic,
                            new[] { typeof(Acacia.Editor.Authoring.AssetActionContext) })!);

                public static Action MissingAssetActionContext(string commandId) =>
                    () => throw new InvalidOperationException($"Asset action '{commandId}' requires a selected asset.");

                public void NodeCreation(string commandId, string menuPath, string displayName, int order) =>
                    Entries.Add($"create {commandId}|{menuPath}|{displayName}|{order}");

                public void Window<TWindow>(Func<TWindow>? create, Windows.EditorWindowDescriptor? descriptor = null)
                    where TWindow : Windows.EditorWindow
                {
                    Entries.Add($"window {typeof(TWindow).FullName} {(create is null ? "fixed" : "creatable")}");
                    if (descriptor is not null)
                    {
                        Entries.Add(
                            $"declared {descriptor.Id}|{descriptor.DisplayName}|{descriptor.Category}|"
                            + $"{descriptor.DefaultDockArea}|{descriptor.Instances}");
                        foreach (var opens in descriptor.Opens ?? Array.Empty<Windows.EditorWindowOpens>())
                            Entries.Add($"opens {descriptor.Id}|{opens.DataType}|{opens.Extension}|{opens.Order}");
                    }
                }

                public void Overlay<TOverlay>(string id, string displayName, bool defaultDisplay, Func<TOverlay> create)
                    where TOverlay : Acacia.Editor.Viewports.EditorOverlay =>
                    Entries.Add($"overlay {id}|{displayName}|{defaultDisplay}|{create().GetType().FullName}");

                public void SettingsPage<TPage>(
                    string path, Acacia.Editor.Settings.SettingsScope scope, string[] keywords, Func<TPage> create)
                    where TPage : Acacia.Editor.Settings.SettingsPage =>
                    Entries.Add($"settings {path}|{scope}|{string.Join(",", keywords)}|{create().GetType().FullName}");

                public void Tool(
                    Acacia.Editor.Authoring.EditorToolDescriptor tool,
                    Func<Acacia.Editor.Authoring.EditorTool> create) =>
                    Entries.Add(
                        $"tool {tool.Id}|{tool.DisplayName}|{tool.Dimensions}|{tool.Icon}|{tool.Order}|"
                        + $"{tool.ComponentTarget?.StableId ?? "none"} {create().GetType().FullName}");

                public void Importer<TImporter>(
                    Acacia.Editor.Assets.AssetImporterDescriptor descriptor,
                    Func<TImporter> create,
                    string? settingsSchemaJson = null)
                    where TImporter : Acacia.Editor.Assets.AssetImporter
                {
                    Entries.Add(
                        $"importer {descriptor.Id} {descriptor.Version} {descriptor.Package} "
                        + $"{string.Join(",", descriptor.Extensions)} {create().GetType().FullName}");
                    if (settingsSchemaJson is not null)
                        Entries.Add($"importerSchema {descriptor.Id} {settingsSchemaJson}");
                }

                public void ComponentEditor(
                    string componentType,
                    string editorType,
                    Func<Acacia.Editor.Inspection.ComponentEditor> create,
                    bool supportsMultiEdit = false)
                {
                    Entries.Add($"componentEditor {componentType} {editorType} {create().GetType().FullName}");
                    if (supportsMultiEdit)
                        Entries.Add($"componentEditorMultiEdit {componentType}");
                }

                public void FieldDrawer(
                    string attribute,
                    string drawerType,
                    Func<Acacia.Editor.Inspection.FieldDrawer> create,
                    bool supportsMultiEdit = false) =>
                    Entries.Add($"fieldDrawer {attribute} {drawerType} {create().GetType().FullName}");

                public void BuildProcessor(
                    Type processorType, int order, Func<Acacia.Editor.Build.BuildProcessor> create)
                {
                    Entries.Add($"buildProcessor {processorType.FullName} {order}");
                    Runs.Add(() => create());
                }

                public void AssetPostprocessor(
                    Type postprocessorType, int order, Func<Acacia.Editor.Assets.AssetPostprocessor> create)
                {
                    Entries.Add($"assetPostprocessor {postprocessorType.FullName} {order}");
                    Runs.Add(() => create());
                }

                public static Action StaticAction(Type type, string methodName) =>
                    (Action)Delegate.CreateDelegate(
                        typeof(Action),
                        type.GetMethod(
                            methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);

                public void Gizmo(
                    string component,
                    string typeName,
                    string methodName,
                    Acacia.Editor.Viewports.GizmoType type,
                    Action<Acacia.Editor.Viewports.GizmoTarget, Acacia.Editor.Viewports.GizmoType> draw)
                {
                    Entries.Add($"gizmo {component} {typeName} {methodName} {(int)type}");
                    Runs.Add(() => draw(new Acacia.Editor.Viewports.GizmoTarget(), type));
                }

                public static Action<Acacia.Editor.Viewports.GizmoTarget, Acacia.Editor.Viewports.GizmoType>
                    StaticGizmo(Type type, string methodName) =>
                    (Action<Acacia.Editor.Viewports.GizmoTarget, Acacia.Editor.Viewports.GizmoType>)
                        Delegate.CreateDelegate(
                            typeof(Action<Acacia.Editor.Viewports.GizmoTarget, Acacia.Editor.Viewports.GizmoType>),
                            type.GetMethod(
                                methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);

                public void Gizmo<T>(
                    string component,
                    string typeName,
                    string methodName,
                    Acacia.Editor.Viewports.GizmoType type,
                    Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType> draw)
                    where T : class
                {
                    Entries.Add($"gizmo {component} {typeName} {methodName} {(int)type}");
                    Runs.Add(() => draw(new Acacia.Editor.Viewports.GizmoTarget<T>(), type));
                }

                public static Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType>
                    StaticGizmo<T>(Type type, string methodName)
                    where T : class =>
                    (Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType>)
                        Delegate.CreateDelegate(
                            typeof(Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType>),
                            type.GetMethod(
                                methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);

                public static Func<bool> StaticPredicate(Type type, string methodName) =>
                    (Func<bool>)Delegate.CreateDelegate(
                        typeof(Func<bool>),
                        type.GetMethod(
                            methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);
            }
        }

        namespace Acacia.Editor.Viewports
        {
            [Flags] public enum GizmoType { Selected = 1, NotSelected = 2 }

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class DrawGizmoAttribute : Attribute
            {
                public DrawGizmoAttribute(GizmoType type) { Type = type; }
                public DrawGizmoAttribute(string componentKey, GizmoType type)
                {
                    ComponentKey = componentKey;
                    Type = type;
                }
                public string? ComponentKey { get; }
                public GizmoType Type { get; }
            }

            public sealed class GizmoTarget { }
            public sealed class GizmoTarget<T> where T : class { }
        }

        namespace Acacia.Editor.Windows
        {
            [AttributeUsage(AttributeTargets.Class, Inherited = false)]
            public sealed class EditorWindowAttribute : Attribute
            {
                public EditorWindowAttribute(string id) { Id = id; }
                public string Id { get; }
                public string DisplayName { get; set; } = "";
                public string Category { get; set; } = "General";
                public DockArea Dock { get; set; } = DockArea.Right;
                public EditorWindowInstances Instances { get; set; }
                public string[] Opens { get; set; } = new string[0];
            }

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class MenuItemAttribute : Attribute
            {
                public MenuItemAttribute(string path) { Path = path; }
                public string Path { get; }
                public int Order { get; set; }
                public bool Validate { get; set; }
                public string? Shortcut { get; set; }
                public string[]? Extensions { get; set; }
            }

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class ShortcutAttribute : Attribute
            {
                public ShortcutAttribute(string id, string shortcut) { Id = id; Shortcut = shortcut; }
                public string Id { get; }
                public string Shortcut { get; }
                public Type? Context { get; set; }
            }

            public abstract class EditorWindow
            {
                protected virtual void OnUpdate() { }
            }
            public enum DockArea { Left, Right, Top, Bottom, Center, Floating }
            public enum EditorWindowInstances { Single, Multiple }
            public sealed record EditorWindowOpens(string DataType, string Extension, int Order = 0);
            public sealed record EditorWindowDescriptor(
                string Id,
                string DisplayName,
                string Category,
                DockArea DefaultDockArea,
                EditorWindowInstances Instances,
                System.Collections.Generic.IReadOnlyList<EditorWindowOpens>? Opens = null);
        }

        namespace Acacia.Editor.Viewports
        {
            [AttributeUsage(AttributeTargets.Class)]
            public sealed class OverlayAttribute : Attribute
            {
                public OverlayAttribute(string id) { Id = id; }
                public string Id { get; }
                public string DisplayName { get; set; } = "";
                public bool DefaultDisplay { get; set; }
            }

            public abstract class EditorOverlay { }
        }

        namespace Acacia.Editor.Settings
        {
            public enum SettingsScope { Project }

            [AttributeUsage(AttributeTargets.Class)]
            public sealed class SettingsPageAttribute : Attribute
            {
                public SettingsPageAttribute(string path) { Path = path; }
                public string Path { get; }
                public SettingsScope Scope { get; set; }
                public string[] Keywords { get; set; } = new string[0];
            }

            public abstract class SettingsPage { }
        }

        namespace Acacia.Editor.Authoring
        {
            public sealed record AssetActionContext(
                string ActionId,
                string Asset,
                string Path,
                IReadOnlyDictionary<string, string> Arguments);

            [Flags]
            public enum EditorTargetDimensions { None = 0, General = 1, D2 = 2, D3 = 4, All = 7 }

            [AttributeUsage(AttributeTargets.Class)]
            public sealed class EditorToolAttribute : Attribute
            {
                public EditorToolAttribute(string id) { Id = id; }
                public string Id { get; }
                public string? DisplayName { get; set; }
                public string Icon { get; set; } = "";
                public Type? ComponentTarget { get; set; }
                public int Order { get; set; }
                public EditorTargetDimensions Dimensions { get; set; } = EditorTargetDimensions.All;
            }

            public abstract class EditorTool { }

            public sealed class EditorToolDescriptor
            {
                public EditorToolDescriptor(
                    string id,
                    string displayName,
                    EditorTargetDimensions dimensions,
                    string icon,
                    int order,
                    ComponentTypeRef? componentTarget = null)
                {
                    Id = id;
                    DisplayName = displayName;
                    Dimensions = dimensions;
                    Icon = icon;
                    Order = order;
                    ComponentTarget = componentTarget;
                }

                public string Id { get; }
                public string DisplayName { get; }
                public EditorTargetDimensions Dimensions { get; }
                public string Icon { get; }
                public int Order { get; }
                public ComponentTypeRef? ComponentTarget { get; }
            }
        }

        namespace Acacia.Editor.Assets
        {
            [AttributeUsage(AttributeTargets.Class)]
            public sealed class AssetImporterAttribute : Attribute
            {
                public AssetImporterAttribute(string id) { Id = id; }
                public string Id { get; }
                public string Version { get; set; } = "0";
                public string[] Extensions { get; set; } = Array.Empty<string>();
            }

            public sealed class AssetImportAnalysisContext
            {
                public string SourcePath => "";
                public string AssetPath => "";
                public void AddSourceInput(string path) { }
                public void AddDependency(string assetPath) { }
            }

            public sealed class AssetImportContext { }

            public abstract class AssetImporter
            {
                protected virtual void Analyze(AssetImportAnalysisContext context) { }
                protected abstract void Import(AssetImportContext context);
            }

            public sealed record AssetImporterDescriptor(
                string Id,
                string Version,
                string Package,
                IReadOnlyList<string> Extensions);
        }

        namespace Acacia.Editor.Inspection
        {
            public abstract class ComponentEditor { }
            public abstract class ComponentEditor<T> : ComponentEditor where T : class { }
            public abstract class FieldDrawer { }

            [AttributeUsage(AttributeTargets.Class, Inherited = false)]
            public sealed class CustomComponentEditorAttribute : Attribute
            {
                public CustomComponentEditorAttribute() { }
                public CustomComponentEditorAttribute(string componentKey) { ComponentKey = componentKey; }
                public string? ComponentKey { get; }
                public bool SupportsMultiEdit { get; set; }
            }

            [AttributeUsage(AttributeTargets.Class, Inherited = false)]
            public sealed class CustomFieldDrawerAttribute : Attribute
            {
                public CustomFieldDrawerAttribute(Type attributeType) { AttributeType = attributeType; }
                public Type AttributeType { get; }
                public bool SupportsMultiEdit { get; set; }
            }
        }

        namespace Acacia.Editor.Build
        {
            public sealed class BuildProfile { }
            public sealed class BuildReport { }

            public abstract class BuildProcessor
            {
                protected virtual void OnPreprocessBuild(BuildProfile profile) { }
                protected virtual void OnPostprocessBuild(BuildReport report) { }
            }
        }

        namespace Acacia.Editor.Assets
        {
            public sealed class AssetChanges { }

            public abstract class AssetPostprocessor
            {
                protected virtual void OnPostprocessAllAssets(AssetChanges changes) { }
            }
        }
        """;
}
