using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void MenuItemOnlyAssembly_EmitsCommandAndMenuItem()
    {
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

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
                declared.Entries
            );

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
                    "window Studio.PaletteWindow creatable",
                },
                declared.Entries
            );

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
            using Acacia.Editor.Windows;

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

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        string[] expected =
        {
            "[MenuItem(Validate = true)] method 'Menus.NotBool()' must be static, return bool and take no parameters.",
            "[MenuItem(Validate = true)] on 'Menus.Second()': menu path 'Tools/Bake' already has a validator.",
            "[MenuItem(Validate = true)] on 'Menus.Orphan()': no [MenuItem(\"Tools/Missing\")] in this assembly to "
                + "validate.",
            "[MenuItem] validator 'Menus.Chorded()' must not name a Shortcut; give it to the item it validates.",
            "[MenuItem] on 'Menus.Blank()': the shortcut must not be empty.",
            "[Shortcut] on 'Menus.NotWindow()': Context 'string' must be a non-generic, non-abstract EditorWindow "
                + "subclass visible to this assembly.",
            "[Shortcut] on 'Menus.Twice()': command 'acme.twice' is already declared in this assembly.",
            "[Shortcut] on 'Menus.NoChord()': the command id and the shortcut must not be empty.",
            "[Shortcut] method 'Menus.Value()' must be static, return void and take no parameters.",
        };
        Assert.Equal(
            expected.OrderBy(message => message, StringComparer.Ordinal),
            messages.OrderBy(message => message, StringComparer.Ordinal)
        );
    }

    [Fact]
    public void AssetMenuItems_SupportAssetActionContextAndExtensions()
    {
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Windows;
            using Acacia.Editor.Authoring;

            namespace Studio
            {
                public static class AssetTools
                {
                    public static string? LastPath;
                    public static string? LastPrivateAction;
                    public static int ExportRuns;

                    [MenuItem("Assets/Inspect Model", Order = 2, Extensions = new[] { ".GLB", "gltf" })]
                    public static void Inspect(AssetActionContext context) => LastPath = context.Path;

                    [MenuItem("Assets/Inspect Private", Extensions = new[] { ".png" })]
                    private static void InspectPrivate(AssetActionContext context) =>
                        LastPrivateAction = context.ActionId + ":" + context.Path;

                    [MenuItem("Assets/Export Model", Extensions = new[] { ".fbx" })]
                    public static void Export() => ExportRuns++;
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "command menu:Assets/Export Model|Export Model|Assets|",
                    "asset menu:Assets/Export Model|Assets/Export Model|Export Model|0|.fbx",
                    "command menu:Assets/Inspect Model|Inspect Model|Assets|",
                    "asset menu:Assets/Inspect Model|Assets/Inspect Model|Inspect Model|2|.glb,.gltf",
                    "command menu:Assets/Inspect Private|Inspect Private|Assets|",
                    "asset menu:Assets/Inspect Private|Assets/Inspect Private|Inspect Private|0|.png",
                },
                declared.Entries
            );

            declared.Runs[0]();
            Assert.Equal(1, declared.StaticField("Studio.AssetTools", "ExportRuns"));
            Assert.Throws<InvalidOperationException>(() => declared.Runs[1]());

            Assert.Equal(2, declared.AssetActions.Count);
            declared.InvokeAssetAction(0, "menu:Assets/Inspect Model", "assets/hero.glb");
            Assert.Equal("assets/hero.glb", declared.StaticField("Studio.AssetTools", "LastPath"));
            declared.InvokeAssetAction(1, "menu:Assets/Inspect Private", "assets/icon.png");
            Assert.Equal(
                "menu:Assets/Inspect Private:assets/icon.png",
                declared.StaticField("Studio.AssetTools", "LastPrivateAction")
            );
        });
    }

    [Fact]
    public void BadAssetMenuItemExtensionsAndParameters_AreCompileErrors()
    {
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Windows;
            using Acacia.Editor.Authoring;

            public static class BadAssetMenus
            {
                [MenuItem("Tools/Not Asset", Extensions = new[] { ".png" })]
                public static void NotAsset() { }

                [MenuItem("Assets/Valid")]
                public static void Valid() { }

                [MenuItem("Assets/Valid", Validate = true, Extensions = new[] { ".png" })]
                public static bool ValidatorWithExtensions() => true;

                [MenuItem("Assets/Empty Ext", Extensions = new[] { " " })]
                public static void EmptyExt() { }

                [MenuItem("Assets/Compound Ext", Extensions = new[] { ".tar.gz" })]
                public static void CompoundExt() { }

                [MenuItem("Assets/Double Dot Ext", Extensions = new[] { "..png" })]
                public static void DoubleDotExt() { }

                [MenuItem("Assets/Symbol Ext", Extensions = new[] { "p$g" })]
                public static void SymbolExt() { }

                [MenuItem("Assets/Non Ascii Ext", Extensions = new[] { ".p\u00f1g" })]
                public static void NonAsciiExt() { }

                [MenuItem("Assets/Dup Ext", Extensions = new[] { ".png", "PNG" })]
                public static void DupExt() { }

                [MenuItem("Assets/Bad Param")]
                public static void BadParam(string wrong) { }

                [MenuItem("Tools/Context On Non Asset")]
                public static void ContextOnNonAsset(AssetActionContext context) { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        const string extRule = "must be ASCII letters, digits, '-' or '_' after an optional leading '.'.";
        string[] expected =
        {
            "[MenuItem] on 'BadAssetMenus.NotAsset()': Extensions is only supported on Assets/ menu items.",
            "[MenuItem] validator 'BadAssetMenus.ValidatorWithExtensions()' must not name Extensions; give them to "
                + "the item it validates.",
            $"[MenuItem] on 'BadAssetMenus.EmptyExt()': extension ' ' {extRule}",
            $"[MenuItem] on 'BadAssetMenus.CompoundExt()': extension '.tar.gz' {extRule}",
            $"[MenuItem] on 'BadAssetMenus.DoubleDotExt()': extension '..png' {extRule}",
            $"[MenuItem] on 'BadAssetMenus.SymbolExt()': extension 'p$g' {extRule}",
            $"[MenuItem] on 'BadAssetMenus.NonAsciiExt()': extension '.p\u00f1g' {extRule}",
            "[MenuItem] on 'BadAssetMenus.DupExt()': extension '.png' is declared more than once.",
            "[MenuItem] method 'BadAssetMenus.BadParam(string)' must be static, return void and take either no "
                + "parameters or a single Acacia.Editor.Authoring.AssetActionContext parameter.",
            "[MenuItem] method 'BadAssetMenus.ContextOnNonAsset(Acacia.Editor.Authoring.AssetActionContext)' must "
                + "be static, return void and take no parameters.",
        };
        Assert.Equal(
            expected.OrderBy(message => message, StringComparer.Ordinal),
            messages.OrderBy(message => message, StringComparer.Ordinal)
        );
    }

    [Fact]
    public void WrongHookSignature_IsCompileError()
    {
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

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

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(4, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains(
                "[OnCodeLoaded] method 'Hooks.Loaded(int)' must be static, return void, and take no parameters "
                    + "or one CodeLoadReason parameter"
            )
        );
        Assert.Contains(messages, message =>
            message.Contains("[OnCodeInitializing] method 'Hooks.Initialize()' must be static")
        );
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
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "hook CodeLoaded Studio.Zeta Loaded 0",
                    "hook CodeInitializing Studio.Alpha+Nested Init 0",
                    "hook CodeInitializing Studio.Zeta A 0",
                    "hook CodeInitializing Studio.Zeta B 0",
                    "hook EnteringEditMode Studio.Alpha+Nested Init 0",
                    "window Studio.EarlierWindow fixed",
                    "window Studio.LaterWindow creatable",
                },
                declared.Entries
            )
        );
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
        fixture.Run(declared =>
            Assert.Equal(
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
                declared.Entries
            )
        );
    }

    [Fact]
    public void OverlayClasses_AreDeclaredThroughTheTableById()
    {
        const string source = """
            using Acacia.Editor.Viewports;

            namespace Studio
            {
                [Overlay("studio.stats", DisplayName = "Stats", DefaultDisplay = true)]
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
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "overlay studio.grid|GridOverlay|False|Studio.Panels+GridOverlay",
                    "overlay studio.stats|Stats|True|Studio.StatsOverlay",
                },
                declared.Entries
            )
        );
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

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(5, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains("[Overlay] class 'NotAnOverlay' must inherit Acacia.Editor.Viewports.EditorOverlay")
        );
        Assert.Contains(messages, message =>
            message.Contains("[Overlay] class 'AbstractOverlay' must not be abstract")
        );
        Assert.Contains(messages, message =>
            message.Contains("[Overlay] class 'NeedsArgument' must have a public or internal parameterless constructor")
        );
        Assert.Contains(messages, message => message.Contains("the overlay id must not be empty"));
        Assert.Contains(messages, message =>
            message.Contains("overlay id 'twice' is already declared in this assembly")
        );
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

                [SettingsPage("Preferences/Grid", Scope = SettingsScope.Project)]
                internal sealed class GridPreferences : SettingsPage { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "settings Preferences/Grid|Project||Studio.GridPreferences",
                    "settings Project/Acme|Project|acme,physics|Studio.AcmeSettings",
                },
                declared.Entries
            )
        );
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

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(6, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains("[SettingsPage] class 'NotAPage' must inherit Acacia.Editor.Settings.SettingsPage")
        );
        Assert.Contains(messages, message =>
            message.Contains("[SettingsPage] class 'AbstractPage' must not be abstract")
        );
        Assert.Contains(messages, message =>
            message.Contains("settings path 'Project//Gap' must not contain empty segments")
        );
        Assert.Contains(messages, message =>
            message.Contains("[SettingsPage] class 'BlankKeyword': a keyword must not be empty")
        );
        Assert.Contains(messages, message => message.Contains("the scope must be SettingsScope.Project"));
        Assert.Contains(messages, message =>
            message.Contains("settings path 'Project/Twice' is already declared in this assembly")
        );
    }

    [Fact]
    public void LifecycleHooks_AcceptZeroArgsOrMatchingReason()
    {
        const string source = """
            using Acacia.Editor;

            namespace Studio
            {
                public static class Hooks
                {
                    public static string? Log;

                    private static void Append(string value) => Log = Log is null ? value : Log + "|" + value;

                    [OnCodeLoaded]
                    public static void LoadedNoArg() => Append("loaded0");

                    [OnCodeLoaded]
                    private static void LoadedPrivate(CodeLoadReason reason) => Append("loaded:" + reason);

                    [OnCodeInitializing]
                    public static void InitializingPublic(CodeLoadReason reason) => Append("init:" + reason);

                    [OnCodeDeinitializing]
                    private static void DeinitializingPrivate(CodeUnloadReason reason) => Append("deinit:" + reason);

                    [OnCodeUnloading]
                    public static void UnloadingPublic(CodeUnloadReason reason) => Append("unload:" + reason);

                    [OnCodeUnloading]
                    private static void UnloadingNoArg() => Append("unload0");

                    [OnExitingEditMode]
                    public static void ExitingEdit() => Append("exitEdit");
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "hook CodeDeinitializing Studio.Hooks DeinitializingPrivate 0 unload",
                    "hook CodeUnloading Studio.Hooks UnloadingNoArg 0",
                    "hook CodeUnloading Studio.Hooks UnloadingPublic 0 unload",
                    "hook CodeLoaded Studio.Hooks LoadedNoArg 0",
                    "hook CodeLoaded Studio.Hooks LoadedPrivate 0 load",
                    "hook CodeInitializing Studio.Hooks InitializingPublic 0 load",
                    "hook ExitingEditMode Studio.Hooks ExitingEdit 0",
                },
                declared.Entries
            );

            declared.Runs[0]();
            declared.Runs[1]();
            declared.Runs[2]();
            declared.InvokeLoadHook(0, "Initial");
            declared.InvokeLoadHook(1, "Reload");
            declared.InvokeUnloadHook(0, "Reload");
            declared.InvokeUnloadHook(1, "Shutdown");
            Assert.Equal(
                "unload0|loaded0|exitEdit|loaded:Initial|init:Reload|deinit:Reload|unload:Shutdown",
                declared.StaticField("Studio.Hooks", "Log")
            );
        });
    }

    [Fact]
    public void LifecycleHooks_RejectInvalidReasonParameters()
    {
        const string source = """
            using Acacia.Editor;

            public static class BadHooks
            {
                [OnCodeLoaded] public static void WrongLoadEnum(CodeUnloadReason reason) { }
                [OnCodeInitializing] public static void ExtraArg(CodeLoadReason reason, int extra) { }
                [OnCodeLoaded] public static void RefArg(ref CodeLoadReason reason) { }
                [OnCodeDeinitializing] public static void WrongUnloadEnum(CodeLoadReason reason) { }
                [OnCodeUnloading] public static void StringArg(string reason) { }
                [OnExitingEditMode] public static void PlayWithLoad(CodeLoadReason reason) { }
                [OnExitingPlayMode] public static void PlayWithUnload(CodeUnloadReason reason) { }
                [OnEnteringEditMode] public static void PlayWithInt(int value) { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] diagnostics = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(8, diagnostics.Length);
        Assert.Contains(diagnostics, m => m.Contains("WrongLoadEnum") && m.Contains("CodeLoadReason"));
        Assert.Contains(diagnostics, m => m.Contains("ExtraArg") && m.Contains("CodeLoadReason"));
        Assert.Contains(diagnostics, m => m.Contains("RefArg") && m.Contains("CodeLoadReason"));
        Assert.Contains(diagnostics, m => m.Contains("WrongUnloadEnum") && m.Contains("CodeUnloadReason"));
        Assert.Contains(diagnostics, m => m.Contains("StringArg") && m.Contains("CodeUnloadReason"));
        Assert.Contains(diagnostics, m => m.Contains("PlayWithLoad") && m.Contains("take no parameters"));
        Assert.Contains(diagnostics, m => m.Contains("PlayWithUnload") && m.Contains("take no parameters"));
        Assert.Contains(diagnostics, m => m.Contains("PlayWithInt") && m.Contains("take no parameters"));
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
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA701");
    }

    private static EditorFixture RunEditorGenerator(string userCode, bool engine = false)
    {
        byte[] editorImage = EmitImage(
            "Acacia.Editor",
            CSharpSyntaxTree.ParseText(FakeEditorSource),
            CoreReferencesWithoutEngine()
        );
        List<MetadataReference> references = PlatformReferences().ToList();
        if (!engine)
            references.Add(MetadataReference.CreateFromImage(editorImage));
        CSharpCompilation compilation = CSharpCompilation.Create(
            engine ? "Acacia.Editor" : "EditorDeclarationFixture",
            engine
                ? new[] { CSharpSyntaxTree.ParseText(FakeEditorSource), CSharpSyntaxTree.ParseText(userCode) }
                : new[] { CSharpSyntaxTree.ParseText(userCode) },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[]
            {
                new BehaviourRegistrationGenerator().AsSourceGenerator(),
                new TreeCodecGenerator().AsSourceGenerator(),
            }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out ImmutableArray<Diagnostic> generatorDiagnostics
        );
        GeneratorRunResult[] results = driver.GetRunResult().Results.ToArray();
        Diagnostic[] errors = generatorDiagnostics
            .Concat(output.GetDiagnostics())
            .Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
            .ToArray();
        return new EditorFixture(
            editorImage,
            output,
            results.SelectMany(result => result.GeneratedSources).Select(generated => generated.HintName).ToArray(),
            errors
        );
    }

    private static byte[] EmitImage(string assemblyName, SyntaxTree tree, IEnumerable<MetadataReference> references)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        return EmitImage(compilation);
    }

    private static byte[] EmitImage(Compilation compilation)
    {
        using var stream = new MemoryStream();
        Microsoft.CodeAnalysis.Emit.EmitResult emit = compilation.Emit(stream);
        Assert.True(emit.Success, string.Join(System.Environment.NewLine, emit.Diagnostics));
        return stream.ToArray();
    }

    private sealed record EditorFixture(
        byte[] EditorImage,
        Compilation Output,
        string[] GeneratedFiles,
        Diagnostic[] Errors
    )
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

                CustomAttributeData attribute = Assert.Single(fixture.GetCustomAttributesData(), data =>
                    data.AttributeType.FullName == "Acacia.Editor.CompilerServices.EditorDeclarationTableAttribute"
                );
                Type sourceType = Assert.IsAssignableFrom<Type>(attribute.ConstructorArguments[0].Value);
                Type tableType = editor.GetType(
                    "Acacia.Editor.CompilerServices.EditorDeclarationTable",
                    throwOnError: true
                )!;
                object table = Activator.CreateInstance(tableType)!;
                sourceType.GetMethod("Declare")!.Invoke(Activator.CreateInstance(sourceType), new[] { table });

                check(
                    new DeclaredTable(
                        fixture,
                        editor,
                        (List<string>)tableType.GetField("Entries")!.GetValue(table)!,
                        (List<Action>)tableType.GetField("Runs")!.GetValue(table)!,
                        (System.Collections.IList)tableType.GetField("LoadHooks")!.GetValue(table)!,
                        (System.Collections.IList)tableType.GetField("UnloadHooks")!.GetValue(table)!,
                        (List<Func<bool>>)tableType.GetField("Validators")!.GetValue(table)!,
                        (System.Collections.IList)tableType.GetField("AssetActions")!.GetValue(table)!
                    )
                );
            }
            finally
            {
                TreeSerializer.ReleaseGameplayAssembly(context);
                context.Unload();
            }
        }
    }

    private sealed record DeclaredTable(
        Assembly Fixture,
        Assembly Editor,
        List<string> Entries,
        List<Action> Runs,
        System.Collections.IList LoadHooks,
        System.Collections.IList UnloadHooks,
        List<Func<bool>> Validators,
        System.Collections.IList AssetActions
    )
    {
        public object? StaticField(string typeName, string fieldName) =>
            Fixture.GetType(typeName, throwOnError: true)!.GetField(fieldName)!.GetValue(null);

        public void InvokeLoadHook(int index, string reasonName)
        {
            Type reasonType = Editor.GetType("Acacia.Editor.CodeLoadReason", throwOnError: true)!;
            ((Delegate)LoadHooks[index]!).DynamicInvoke(Enum.Parse(reasonType, reasonName));
        }

        public void InvokeUnloadHook(int index, string reasonName)
        {
            Type reasonType = Editor.GetType("Acacia.Editor.CodeUnloadReason", throwOnError: true)!;
            ((Delegate)UnloadHooks[index]!).DynamicInvoke(Enum.Parse(reasonType, reasonName));
        }

        public void InvokeAssetAction(int index, string actionId, string path)
        {
            Type contextType = Editor.GetType("Acacia.Editor.Authoring.AssetActionContext", throwOnError: true)!;
            object context = Activator.CreateInstance(
                contextType,
                actionId,
                "asset-id",
                path,
                new Dictionary<string, string>()
            )!;
            ((Delegate)AssetActions[index]!).DynamicInvoke(context);
        }
    }
}
