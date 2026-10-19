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

                public static Func<bool> StaticPredicate(Type type, string methodName) =>
                    (Func<bool>)Delegate.CreateDelegate(
                        typeof(Func<bool>),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);
            }
        }

        namespace Acacia.Editor.Windows
        {
            public abstract class EditorWindow { }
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
