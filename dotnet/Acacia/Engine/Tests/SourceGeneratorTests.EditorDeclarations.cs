using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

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

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class MenuItemAttribute : Attribute
            {
                public MenuItemAttribute(string path) { Path = path; }
                public string Path { get; }
                public int Order { get; set; }
                public bool Validate { get; set; }
                public string? Shortcut { get; set; }
            }

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class ShortcutAttribute : Attribute
            {
                public ShortcutAttribute(string id, string shortcut) { Id = id; Shortcut = shortcut; }
                public string Id { get; }
                public string Shortcut { get; }
                public Type? Context { get; set; }
            }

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

            public sealed class EditorWindowField
            {
                public EditorWindowField(Type declaringType, string name)
                {
                    DeclaringType = declaringType;
                    Name = name;
                }

                public Type DeclaringType { get; }
                public string Name { get; }
            }

            public sealed class EditorDeclarationTable
            {
                public readonly List<string> Entries = new List<string>();
                public readonly List<Action> Runs = new List<Action>();
                public readonly List<Func<bool>> Validators = new List<Func<bool>>();

                public void Hook(EditorHook hook, string typeName, string methodName, int order, Action run)
                {
                    Entries.Add($"hook {hook} {typeName} {methodName} {order}");
                    Runs.Add(run);
                }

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

                public void AssetAction(string commandId, string menuPath, string displayName, int order) =>
                    Entries.Add($"asset {commandId}|{menuPath}|{displayName}|{order}");

                public void NodeCreation(string commandId, string menuPath, string displayName, int order) =>
                    Entries.Add($"create {commandId}|{menuPath}|{displayName}|{order}");

                public void Window(Type windowType, Func<Acacia.Editor.Windows.EditorWindow>? create, EditorWindowField[] fields) =>
                    Entries.Add($"window {windowType.FullName} {(create is null ? "fixed" : "creatable")} [{string.Join(",", Array.ConvertAll(fields, field => field.DeclaringType.Name + "." + field.Name))}]");

                public void Overlay<TOverlay>(string id, string title, bool defaultDisplay, Func<TOverlay> create)
                    where TOverlay : Acacia.Editor.Viewports.EditorOverlay =>
                    Entries.Add($"overlay {id}|{title}|{defaultDisplay}|{create().GetType().FullName}");

                public void SettingsPage<TPage>(string path, Acacia.Editor.Settings.SettingsScope scope, string[] keywords, Func<TPage> create)
                    where TPage : Acacia.Editor.Settings.SettingsPage =>
                    Entries.Add($"settings {path}|{scope}|{string.Join(",", keywords)}|{create().GetType().FullName}");

                public void Tool(Acacia.Editor.Authoring.EditorToolDescriptor tool, Func<Acacia.Editor.Authoring.EditorTool> create) =>
                    Entries.Add($"tool {tool.Id}|{tool.DisplayName}|{tool.Dimensions}|{tool.Icon}|{tool.Order}|{tool.ComponentTarget ?? "none"} {create().GetType().FullName}");

                public void Importer(Acacia.Editor.Assets.AssetImporterDescriptor descriptor, Func<Acacia.Editor.Assets.AssetImporter> create) =>
                    Entries.Add($"importer {descriptor.Id} {descriptor.AlgorithmVersion} {descriptor.Package} {string.Join(",", descriptor.Extensions)} {descriptor.Stage} {create().GetType().FullName}");

                public void ComponentEditor(
                    string componentType,
                    string editorType,
                    Func<Acacia.Editor.Inspection.ComponentEditor> create) =>
                    Entries.Add($"componentEditor {componentType} {editorType} {create().GetType().FullName}");

                public void BuildProcessor(Type processorType, int order, Func<Acacia.Editor.Build.BuildProcessor> create)
                {
                    Entries.Add($"buildProcessor {processorType.FullName} {order}");
                    Runs.Add(() => create());
                }

                public void AssetPostprocessor(Type postprocessorType, int order, Func<Acacia.Editor.Assets.AssetPostprocessor> create)
                {
                    Entries.Add($"assetPostprocessor {postprocessorType.FullName} {order}");
                    Runs.Add(() => create());
                }

                public static Action StaticAction(Type type, string methodName) =>
                    (Action)Delegate.CreateDelegate(
                        typeof(Action),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);

                public void Gizmo<T>(string component, string typeName, string methodName, Acacia.Editor.Viewports.GizmoType type, Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType> draw)
                    where T : class
                {
                    Entries.Add($"gizmo {component} {typeName} {methodName} {(int)type}");
                    Runs.Add(() => draw(new Acacia.Editor.Viewports.GizmoTarget<T>(), type));
                }

                public static Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType> StaticGizmo<T>(Type type, string methodName)
                    where T : class =>
                    (Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType>)Delegate.CreateDelegate(
                        typeof(Action<Acacia.Editor.Viewports.GizmoTarget<T>, Acacia.Editor.Viewports.GizmoType>),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);

                public static Func<bool> StaticPredicate(Type type, string methodName) =>
                    (Func<bool>)Delegate.CreateDelegate(
                        typeof(Func<bool>),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);
            }
        }

        namespace Acacia.Editor.Viewports
        {
            [Flags] public enum GizmoType { Selected = 1, NotSelected = 2 }

            [AttributeUsage(AttributeTargets.Method)]
            public sealed class DrawGizmoAttribute : Attribute
            {
                public DrawGizmoAttribute(GizmoType type) { Type = type; }
                public GizmoType Type { get; }
            }

            public sealed class GizmoTarget<T> where T : class { }
        }

        namespace Acacia.Editor.Windows
        {
            public abstract class EditorWindow { }
        }

        namespace Acacia.Editor.Viewports
        {
            [AttributeUsage(AttributeTargets.Class)]
            public sealed class OverlayAttribute : Attribute
            {
                public OverlayAttribute(string id) { Id = id; }
                public string Id { get; }
                public string Title { get; set; } = "";
                public bool DefaultDisplay { get; set; }
            }

            public abstract class EditorOverlay { }
        }

        namespace Acacia.Editor.Settings
        {
            public enum SettingsScope { Project, User }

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
            [Flags]
            public enum EditorTargetDimensions { None = 0, General = 1, D2 = 2, D3 = 4, All = 7 }

            [AttributeUsage(AttributeTargets.Class)]
            public sealed class EditorToolAttribute : Attribute
            {
                public EditorToolAttribute(string id) { Id = id; }
                public string Id { get; }
                public string? Name { get; set; }
                public string Icon { get; set; } = "";
                public Type? ComponentTarget { get; set; }
                public int Order { get; set; }
                public EditorTargetDimensions Dimensions { get; set; } = EditorTargetDimensions.All;
            }

            public abstract class EditorTool { }

            public sealed class EditorToolDescriptor
            {
                public EditorToolDescriptor(string id, string displayName, EditorTargetDimensions dimensions, string icon, int order, string? componentTarget = null)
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
                public string? ComponentTarget { get; }
            }
        }

        namespace Acacia.Editor.Assets
        {
            [AttributeUsage(AttributeTargets.Class)]
            public sealed class AssetImporterAttribute : Attribute
            {
                public AssetImporterAttribute(string id) { Id = id; }
                public string Id { get; }
                public int Version { get; set; } = 1;
                public string[] Extensions { get; set; } = Array.Empty<string>();
            }

            public sealed class AssetImportContext { }

            public abstract class AssetImporter
            {
                public abstract void Import(AssetImportContext context);
            }

            public enum AssetImportStage { Source, Aggregate }

            public sealed record AssetImporterDescriptor(
                string Id,
                string AlgorithmVersion,
                string Package,
                IReadOnlyList<string> Extensions,
                AssetImportStage Stage);
        }

        namespace Acacia.Editor.Inspection
        {
            public abstract class ComponentEditor { }
            public abstract class ComponentEditor<T> : ComponentEditor where T : class { }
        }

        namespace Acacia.Editor.Build
        {
            public sealed class BuildProfile { }
            public sealed class BuildReport { }

            public abstract class BuildProcessor
            {
                public virtual void OnPreprocessBuild(BuildProfile profile) { }
                public virtual void OnPostprocessBuild(BuildReport report) { }
            }
        }

        namespace Acacia.Editor.Assets
        {
            public sealed class AssetChanges { }

            public abstract class AssetPostprocessor
            {
                public virtual void OnPostprocessAllAssets(AssetChanges changes) { }
            }
        }
        """;

    [Fact]
    public void MenuItemOnlyAssembly_EmitsCommandAndMenuItem()
    {
        const string source = """
            using Acacia.Editor;

            namespace Studio.Tools
            {
                public static class Baking
                {
                    public static int Runs;

                    [MenuItem("Tools/Bake Lights", Order = 20)]
                    private static void Bake() => Runs++;
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "command menu:Tools/Bake Lights|Bake Lights|Tools|",
                    "menu Tools/Bake Lights|menu:Tools/Bake Lights|20",
                },
                declared.Entries);

            declared.Runs.Single()();
            Assert.Equal(1, declared.StaticField("Studio.Tools.Baking", "Runs"));
        });
    }

    [Fact]
    public void MenuRoots_LowerToAssetActionAndNodeCreation()
    {
        // Assets/ and Create/ items become an asset action and a create-menu
        // entry that run their command; a validator and the shortcuts are
        // listed beside the commands they belong to.
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            namespace Studio
            {
                public static class Tools
                {
                    public static bool Ready;
                    public static int Reimports;

                    [MenuItem("Tools/Bake Lights", Shortcut = "Ctrl+Shift+B")]
                    public static void Bake() { }

                    [MenuItem("Tools/Bake Lights", Validate = true)]
                    private static bool CanBake() => Ready;

                    [MenuItem("Assets/Reimport Textures")]
                    public static void Reimport() => Reimports++;

                    [MenuItem("Create/Acme/Spawner", Order = 3)]
                    public static void CreateSpawner() { }

                    [Shortcut("acme.palette.next", "Tab", Context = typeof(PaletteWindow))]
                    internal static void Next() { }
                }

                public sealed class PaletteWindow : EditorWindow { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "command menu:Assets/Reimport Textures|Reimport Textures|Assets|",
                    "asset menu:Assets/Reimport Textures|Assets/Reimport Textures|Reimport Textures|0",
                    "command menu:Create/Acme/Spawner|Spawner|Create|",
                    "create menu:Create/Acme/Spawner|Create/Acme/Spawner|Spawner|3",
                    "command menu:Tools/Bake Lights|Bake Lights|Tools|",
                    "menu Tools/Bake Lights|menu:Tools/Bake Lights|0",
                    "shortcut menu:Tools/Bake Lights|Ctrl+Shift+B|",
                    "validator menu:Tools/Bake Lights",
                    "command acme.palette.next|Next|Shortcuts|",
                    "shortcut acme.palette.next|Tab|Studio.PaletteWindow",
                    "window Studio.PaletteWindow creatable []",
                },
                declared.Entries);

            declared.Runs[0]();
            Assert.Equal(1, declared.StaticField("Studio.Tools", "Reimports"));
            Func<bool> canBake = Assert.Single(declared.Validators);
            Assert.False(canBake());
            declared.Fixture.GetType("Studio.Tools", throwOnError: true)!.GetField("Ready")!.SetValue(null, true);
            Assert.True(canBake());
        });
    }

    [Fact]
    public void BadValidatorsAndShortcuts_AreCompileErrors()
    {
        const string source = """
            using Acacia.Editor;

            public static class Menus
            {
                [MenuItem("Tools/Bake")] public static void Bake() { }
                [MenuItem("Tools/Bake", Validate = true)] public static void NotBool() { }
                [MenuItem("Tools/Bake", Validate = true)] public static bool First() => true;
                [MenuItem("Tools/Bake", Validate = true)] public static bool Second() => true;
                [MenuItem("Tools/Missing", Validate = true)] public static bool Orphan() => true;
                [MenuItem("Tools/Other", Validate = true, Shortcut = "F5")] public static bool Chorded() => true;
                [MenuItem("Tools/Blank", Shortcut = " ")] public static void Blank() { }

                [Shortcut("acme.next", "Tab", Context = typeof(string))] public static void NotWindow() { }
                [Shortcut("acme.twice", "F6")] public static void Once() { }
                [Shortcut("acme.twice", "F7")] public static void Twice() { }
                [Shortcut("acme.none", "")] public static void NoChord() { }
                [Shortcut("acme.value", "F8")] public static int Value() => 0;
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture.Errors
            .Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        string[] expected =
        {
            "[MenuItem(Validate = true)] method 'Menus.NotBool()' must be static, return bool and take no parameters.",
            "[MenuItem(Validate = true)] on 'Menus.Second()': menu path 'Tools/Bake' already has a validator.",
            "[MenuItem(Validate = true)] on 'Menus.Orphan()': no [MenuItem(\"Tools/Missing\")] in this assembly to validate.",
            "[MenuItem] validator 'Menus.Chorded()' must not name a Shortcut; give it to the item it validates.",
            "[MenuItem] on 'Menus.Blank()': the shortcut must not be empty.",
            "[Shortcut] on 'Menus.NotWindow()': Context 'string' must be a non-generic, non-abstract EditorWindow subclass visible to this assembly.",
            "[Shortcut] on 'Menus.Twice()': command 'acme.twice' is already declared in this assembly.",
            "[Shortcut] on 'Menus.NoChord()': the command id and the shortcut must not be empty.",
            "[Shortcut] method 'Menus.Value()' must be static, return void and take no parameters.",
        };
        Assert.Equal(
            expected.OrderBy(message => message, StringComparer.Ordinal),
            messages.OrderBy(message => message, StringComparer.Ordinal));
    }

    [Fact]
    public void WrongHookSignature_IsCompileError()
    {
        const string source = """
            using Acacia.Editor;

            public sealed class Hooks
            {
                [OnCodeLoaded]
                private static int Loaded(int value) => value;

                [OnCodeInitializing]
                public void Initialize() { }

                [OnExitingPlayMode]
                public static void Generic<T>() { }

                [MenuItem("Tools")]
                public static void NoRoot() { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture.Errors
            .Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(4, messages.Length);
        Assert.Contains(messages, message => message.Contains("[OnCodeLoaded] method 'Hooks.Loaded(int)' must be static, return void and take no parameters"));
        Assert.Contains(messages, message => message.Contains("[OnCodeInitializing] method 'Hooks.Initialize()' must be static"));
        Assert.Contains(messages, message => message.Contains("'Hooks.Generic<T>()' must not be generic"));
        Assert.Contains(messages, message => message.Contains("menu path 'Tools' must name a menu and an item"));
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void Hooks_AreListedByHookThenTypeThenMethod_AndWindowsByName()
    {
        const string source = """
            using System;
            using Acacia.Editor;
            using Acacia.Editor.Windows;
            using Acacia.Engine;

            namespace Studio
            {
                public static class Zeta
                {
                    [OnCodeInitializing] public static void B() { }
                    [OnCodeInitializing] public static void A() { }
                    [OnCodeLoaded] internal static void Loaded() { }
                }

                public static class Alpha
                {
                    public static class Nested
                    {
                        [OnCodeInitializing, OnEnteringEditMode] private static void Init() { }
                    }
                }

                public abstract class ToolWindow : EditorWindow
                {
                    public float Zoom;
                }

                public sealed class LaterWindow : ToolWindow
                {
                    public int Count;
                    [SerializeField] private string note = "";
                    [NonSerialized] public int Skipped;
                    private int hidden;
                    public readonly int Fixed;
                    public static int Shared;
                    public string Title { get; set; } = "";
                }

                public sealed class EarlierWindow : EditorWindow
                {
                    private EarlierWindow() { }
                }

                public sealed class GenericWindow<T> : EditorWindow { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared => Assert.Equal(
            new[]
            {
                "hook CodeLoaded Studio.Zeta Loaded 0",
                "hook CodeInitializing Studio.Alpha+Nested Init 0",
                "hook CodeInitializing Studio.Zeta A 0",
                "hook CodeInitializing Studio.Zeta B 0",
                "hook EnteringEditMode Studio.Alpha+Nested Init 0",
                "window Studio.EarlierWindow fixed []",
                "window Studio.LaterWindow creatable [LaterWindow.Count,LaterWindow.note,ToolWindow.Zoom]",
            },
            declared.Entries));
    }

    [Fact]
    public void LifecycleHooks_EmitInFixedOrder_WithExecutionOrderOverride()
    {
        // Declared out of order: the table lists the reload's hooks in the
        // order they run, then [ExecutionOrder] (the method's over its
        // class's), then type full name, then method name.
        const string source = """
            using Acacia.Editor;
            using Acacia.Engine;

            namespace Studio
            {
                public static class Beta
                {
                    [OnCodeInitializing] public static void Initialize() { }
                    [OnCodeLoaded] public static void Loaded() { }
                    [OnCodeUnloading] public static void Unloading() { }
                    [OnCodeDeinitializing] public static void Deinitialize() { }
                }

                public static class Alpha
                {
                    [OnCodeInitializing, ExecutionOrder(10)] public static void Late() { }
                    [OnCodeInitializing] public static void Initialize() { }
                    [OnCodeDeinitializing] public static void Deinitialize() { }
                }

                [ExecutionOrder(-10)]
                public static class Zeta
                {
                    [OnCodeInitializing] public static void Initialize() { }
                    [OnCodeInitializing, ExecutionOrder(20)] public static void Last() { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared => Assert.Equal(
            new[]
            {
                "hook CodeDeinitializing Studio.Alpha Deinitialize 0",
                "hook CodeDeinitializing Studio.Beta Deinitialize 0",
                "hook CodeUnloading Studio.Beta Unloading 0",
                "hook CodeLoaded Studio.Beta Loaded 0",
                "hook CodeInitializing Studio.Zeta Initialize -10",
                "hook CodeInitializing Studio.Alpha Initialize 0",
                "hook CodeInitializing Studio.Beta Initialize 0",
                "hook CodeInitializing Studio.Alpha Late 10",
                "hook CodeInitializing Studio.Zeta Last 20",
            },
            declared.Entries));
    }

    [Fact]
    public void OverlayClasses_AreDeclaredThroughTheTableById()
    {
        const string source = """
            using Acacia.Editor.Viewports;

            namespace Studio
            {
                [Overlay("studio.stats", Title = "Stats", DefaultDisplay = true)]
                public sealed class StatsOverlay : EditorOverlay { }

                public static class Panels
                {
                    [Overlay("studio.grid")]
                    internal sealed class GridOverlay : EditorOverlay
                    {
                        internal GridOverlay() { }
                    }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
        fixture.Run(declared => Assert.Equal(
            new[]
            {
                "overlay studio.grid|GridOverlay|False|Studio.Panels+GridOverlay",
                "overlay studio.stats|Stats|True|Studio.StatsOverlay",
            },
            declared.Entries));
    }

    [Fact]
    public void InvalidOverlayClass_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Viewports;

            [Overlay("plain")]
            public sealed class NotAnOverlay { }

            [Overlay("abstract")]
            public abstract class AbstractOverlay : EditorOverlay { }

            [Overlay("needs.argument")]
            public sealed class NeedsArgument : EditorOverlay
            {
                public NeedsArgument(int value) { }
            }

            [Overlay(" ")]
            public sealed class BlankId : EditorOverlay { }

            [Overlay("twice")]
            public sealed class First : EditorOverlay { }

            [Overlay("twice")]
            public sealed class Second : EditorOverlay { }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture.Errors
            .Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(5, messages.Length);
        Assert.Contains(messages, message => message.Contains("[Overlay] class 'NotAnOverlay' must inherit Acacia.Editor.Viewports.EditorOverlay"));
        Assert.Contains(messages, message => message.Contains("[Overlay] class 'AbstractOverlay' must not be abstract"));
        Assert.Contains(messages, message => message.Contains("[Overlay] class 'NeedsArgument' must have a public or internal parameterless constructor"));
        Assert.Contains(messages, message => message.Contains("the overlay id must not be empty"));
        Assert.Contains(messages, message => message.Contains("overlay id 'twice' is already declared in this assembly"));
    }

    [Fact]
    public void SettingsPageClasses_AreDeclaredThroughTheTableByPath()
    {
        const string source = """
            using Acacia.Editor.Settings;

            namespace Studio
            {
                [SettingsPage("Project/Acme", Keywords = new[] { "acme", "physics" })]
                public sealed class AcmeSettings : SettingsPage { }

                [SettingsPage("Preferences/Grid", Scope = SettingsScope.User)]
                internal sealed class GridPreferences : SettingsPage { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
        fixture.Run(declared => Assert.Equal(
            new[]
            {
                "settings Preferences/Grid|User||Studio.GridPreferences",
                "settings Project/Acme|Project|acme,physics|Studio.AcmeSettings",
            },
            declared.Entries));
    }

    [Fact]
    public void InvalidSettingsPageClass_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Settings;

            [SettingsPage("Project/Plain")]
            public sealed class NotAPage { }

            [SettingsPage("Project/Abstract")]
            public abstract class AbstractPage : SettingsPage { }

            [SettingsPage("Project//Gap")]
            public sealed class EmptySegment : SettingsPage { }

            [SettingsPage("Project/Blank Keyword", Keywords = new[] { "ok", " " })]
            public sealed class BlankKeyword : SettingsPage { }

            [SettingsPage("Project/Odd", Scope = (SettingsScope)7)]
            public sealed class UnknownScope : SettingsPage { }

            [SettingsPage("Project/Twice")]
            public sealed class First : SettingsPage { }

            [SettingsPage("Project/Twice")]
            public sealed class Second : SettingsPage { }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture.Errors
            .Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(6, messages.Length);
        Assert.Contains(messages, message => message.Contains("[SettingsPage] class 'NotAPage' must inherit Acacia.Editor.Settings.SettingsPage"));
        Assert.Contains(messages, message => message.Contains("[SettingsPage] class 'AbstractPage' must not be abstract"));
        Assert.Contains(messages, message => message.Contains("settings path 'Project//Gap' must not contain empty segments"));
        Assert.Contains(messages, message => message.Contains("[SettingsPage] class 'BlankKeyword': a keyword must not be empty"));
        Assert.Contains(messages, message => message.Contains("the scope must be SettingsScope.Project or SettingsScope.User"));
        Assert.Contains(messages, message => message.Contains("settings path 'Project/Twice' is already declared in this assembly"));
    }

    [Fact]
    public void AssemblyWithoutEditorDeclarations_EmitsNoTable()
    {
        EditorFixture withEditor = RunEditorGenerator("public static class Plain { public static void Run() { } }");
        Assert.Empty(withEditor.Errors);
        Assert.DoesNotContain("EditorDeclarations.g.cs", withEditor.GeneratedFiles);

        RunBehaviourGenerator(
            "public static class Plain { public static void Run() { } }",
            out _,
            out ImmutableArray<Diagnostic> diagnostics);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA701");
    }

    private static EditorFixture RunEditorGenerator(string userCode)
    {
        byte[] editorImage = EmitImage(
            "Acacia.Editor",
            CSharpSyntaxTree.ParseText(FakeEditorSource),
            CoreReferencesWithoutEngine());
        List<MetadataReference> references = PlatformReferences().ToList();
        references.Add(MetadataReference.CreateFromImage(editorImage));
        CSharpCompilation compilation = CSharpCompilation.Create(
            "EditorDeclarationFixture",
            new[] { CSharpSyntaxTree.ParseText(userCode) },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out ImmutableArray<Diagnostic> generatorDiagnostics);
        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Diagnostic[] errors = generatorDiagnostics
            .Concat(output.GetDiagnostics())
            .Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
            .ToArray();
        return new EditorFixture(
            editorImage,
            output,
            result.GeneratedSources.Select(generated => generated.HintName).ToArray(),
            errors);
    }

    private static byte[] EmitImage(string assemblyName, SyntaxTree tree, IEnumerable<MetadataReference> references)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        return EmitImage(compilation);
    }

    private static byte[] EmitImage(Compilation compilation)
    {
        using var stream = new MemoryStream();
        Microsoft.CodeAnalysis.Emit.EmitResult emit = compilation.Emit(stream);
        Assert.True(emit.Success, string.Join(Environment.NewLine, emit.Diagnostics));
        return stream.ToArray();
    }

    private sealed record EditorFixture(
        byte[] EditorImage,
        Compilation Output,
        string[] GeneratedFiles,
        Diagnostic[] Errors)
    {
        // Load the fixture beside its fake editor in a collectible context, run
        // the generated Declare into a recording table, and hand that to `check`.
        public void Run(Action<DeclaredTable> check)
        {
            var context = new AssemblyLoadContext("EditorDeclarationFixture", isCollectible: true);
            try
            {
                using var scope = ScriptRuntime.EnterEditorPluginContext();
                Assembly editor = context.LoadFromStream(new MemoryStream(EditorImage));
                context.Resolving += (_, name) => name.Name == "Acacia.Editor" ? editor : null;
                Assembly fixture = context.LoadFromStream(new MemoryStream(EmitImage(Output)));

                CustomAttributeData attribute = Assert.Single(
                    fixture.GetCustomAttributesData(),
                    data => data.AttributeType.FullName == "Acacia.Editor.EditorDeclarationTableAttribute");
                Type sourceType = Assert.IsAssignableFrom<Type>(attribute.ConstructorArguments[0].Value);
                Type tableType = editor.GetType("Acacia.Editor.EditorDeclarationTable", throwOnError: true)!;
                object table = Activator.CreateInstance(tableType)!;
                sourceType.GetMethod("Declare")!.Invoke(Activator.CreateInstance(sourceType), new[] { table });

                check(new DeclaredTable(
                    fixture,
                    (List<string>)tableType.GetField("Entries")!.GetValue(table)!,
                    (List<Action>)tableType.GetField("Runs")!.GetValue(table)!,
                    (List<Func<bool>>)tableType.GetField("Validators")!.GetValue(table)!));
            }
            finally
            {
                context.Unload();
            }
        }
    }

    private sealed record DeclaredTable(
        Assembly Fixture,
        List<string> Entries,
        List<Action> Runs,
        List<Func<bool>> Validators)
    {
        public object? StaticField(string typeName, string fieldName) =>
            Fixture.GetType(typeName, throwOnError: true)!.GetField(fieldName)!.GetValue(null);
    }
}
