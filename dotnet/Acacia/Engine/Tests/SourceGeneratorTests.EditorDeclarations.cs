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

            public abstract class EditorPlugin { }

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

                public void Plugin(Func<EditorPlugin> create) =>
                    Entries.Add("plugin " + create().GetType().FullName);

                public void ComponentEditor(
                    string componentType,
                    string editorType,
                    Func<Acacia.Editor.Inspection.ComponentEditor> create) =>
                    Entries.Add($"componentEditor {componentType} {editorType} {create().GetType().FullName}");

                public static Action StaticAction(Type type, string methodName) =>
                    (Action)Delegate.CreateDelegate(
                        typeof(Action),
                        type.GetMethod(methodName, BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic)!);
            }
        }

        namespace Acacia.Editor.Inspection
        {
            public abstract class ComponentEditor { }
            public abstract class ComponentEditor<T> : ComponentEditor where T : class { }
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
    public void Hooks_AreListedByHookThenTypeThenMethod_AndPluginsByName()
    {
        const string source = """
            using Acacia.Editor;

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

                public sealed class LaterPlugin : EditorPlugin { }
                public sealed class EarlierPlugin : EditorPlugin { }
                public abstract class AbstractPlugin : EditorPlugin { }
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
                "plugin Studio.EarlierPlugin",
                "plugin Studio.LaterPlugin",
            },
            declared.Entries));
    }

    [Fact]
    public void ComponentEditor_IsDeclaredByItsComponentDescriptorKey()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }
                public abstract class SharedEditor<T> : ComponentEditor<T> where T : AcaciaScript { }
                public sealed class TurretEditor : SharedEditor<Turret> { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared => Assert.Equal(
            new[] { "componentEditor script://GameAssembly/Game.Turret Game.TurretEditor Game.TurretEditor" },
            declared.Entries));
    }

    [Fact]
    public void SecondComponentEditorForOneType_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }
                public sealed class TurretEditor : ComponentEditor<Turret> { }
                public sealed class OtherTurretEditor : ComponentEditor<Turret> { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Diagnostic error = Assert.Single(fixture.Errors, diagnostic => diagnostic.Id == "ACACIA701");
        Assert.Contains(
            "'Game.OtherTurretEditor' and 'Game.TurretEditor' both edit 'Game.Turret'",
            error.GetMessage());
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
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
