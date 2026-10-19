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

                public void Window(Type windowType, Func<Acacia.Editor.Windows.EditorWindow>? create, EditorWindowField[] fields) =>
                    Entries.Add($"window {windowType.FullName} {(create is null ? "fixed" : "creatable")} [{string.Join(",", Array.ConvertAll(fields, field => field.DeclaringType.Name + "." + field.Name))}]");

                public void Tool(Acacia.Editor.Authoring.EditorToolDescriptor tool, Func<Acacia.Editor.Authoring.EditorTool> create) =>
                    Entries.Add($"tool {tool.Id}|{tool.DisplayName}|{tool.Dimensions}|{tool.Icon}|{tool.Order}|{tool.ComponentTarget ?? "none"} {create().GetType().FullName}");

                public static Action StaticAction(Type type, string methodName) =>
                    (Action)Delegate.CreateDelegate(
                        typeof(Action),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);
            }
        }

        namespace Acacia.Editor.Windows
        {
            public abstract class EditorWindow { }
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
                    (List<Action>)tableType.GetField("Runs")!.GetValue(table)!));
            }
            finally
            {
                context.Unload();
            }
        }
    }

    private sealed record DeclaredTable(Assembly Fixture, List<string> Entries, List<Action> Runs)
    {
        public object? StaticField(string typeName, string fieldName) =>
            Fixture.GetType(typeName, throwOnError: true)!.GetField(fieldName)!.GetValue(null);
    }
}
