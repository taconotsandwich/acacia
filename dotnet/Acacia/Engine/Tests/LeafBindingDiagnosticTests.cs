using System.Collections.Immutable;
using System.Linq;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

// In-memory generator harness for the LeafBindingGenerator, mirroring the
// CSharpGeneratorDriver pattern used by InterfaceMisuseDiagnosticTests. The
// kernel surface the generator references is provided as source stubs so the
// synthetic compilation resolves [Condition]/[Task]/[Action], LeafTable,
// LayerStatus, ILeafProvider, LeafKind, and LeafCatalogEntry by symbol name.
public class LeafBindingDiagnosticTests
{
    // The user-code `using` directive must precede the stub namespace block to
    // avoid CS1529 in the synthetic compilation (same constraint the existing
    // InterfaceMisuseDiagnosticTests harness documents). Run() prepends it, so
    // per-test source snippets must NOT declare their own using.
    private const string Usings = "using Acacia.Engine.Behavior;\n";

    private const string KernelStubs = @"
namespace Acacia.Engine.Behavior
{
    public enum LayerStatus { Running, Success, Failure }
    public enum LeafKind { Condition, Task, Action }

    public sealed class LeafTable
    {
        public void Condition(string name, System.Func<bool> fn) {}
        public void Task(string name, System.Func<LayerStatus> fn) {}
        public void Action(string name, System.Action fn) {}
    }

    public interface ILeafProvider { void BindLeaves(LeafTable table); }

    public readonly struct LeafCatalogEntry
    {
        public LeafCatalogEntry(string name, LeafKind kind, string signature, string? category, string? tooltip) {}
    }

    [System.AttributeUsage(System.AttributeTargets.Method)]
    public sealed class ConditionAttribute : System.Attribute
    {
        public ConditionAttribute(string? name = null) {}
        public string? Category { get; set; }
        public string? Tooltip { get; set; }
    }

    [System.AttributeUsage(System.AttributeTargets.Method)]
    public sealed class TaskAttribute : System.Attribute
    {
        public TaskAttribute(string? name = null) {}
        public string? Category { get; set; }
        public string? Tooltip { get; set; }
    }

    [System.AttributeUsage(System.AttributeTargets.Method)]
    public sealed class ActionAttribute : System.Attribute
    {
        public ActionAttribute(string? name = null) {}
        public string? Category { get; set; }
        public string? Tooltip { get; set; }
    }
}
";

    private static MetadataReference[] CoreReferences()
    {
        var runtimeDir = System.IO.Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        return new[]
        {
            MetadataReference.CreateFromFile(typeof(object).Assembly.Location),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Runtime.dll")),
            MetadataReference.CreateFromFile(System.IO.Path.Combine(runtimeDir, "System.Collections.dll")),
        };
    }

    private static GeneratorDriver Run(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(Usings + KernelStubs + source);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "LeafBindingTestAssembly",
            new[] { tree },
            CoreReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, nullableContextOptions: NullableContextOptions.Enable));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new LeafBindingGenerator().AsSourceGenerator());
        return driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);
    }

    private static ImmutableArray<Diagnostic> Diagnostics(string source, string id) =>
        Run(source).GetRunResult().Diagnostics.Where(d => d.Id == id).ToImmutableArray();

    private static string? GeneratedSource(string source)
    {
        var results = Run(source).GetRunResult().Results[0].GeneratedSources;
        return results.Length > 0 ? results[0].SourceText.ToString() : null;
    }

    [Fact]
    public void ValidLeafClass_NoDiagnostics_EmitsProvider()
    {
        string source = @"
partial class Brain
{
    [Condition] public bool IsHungry() => true;
    [Task] public LayerStatus Attack() => LayerStatus.Success;
    [Action] public void Roar() {}
}
";
        Assert.Empty(Run(source).GetRunResult().Diagnostics);
        string? generated = GeneratedSource(source);
        Assert.NotNull(generated);
        Assert.Contains("partial class Brain : global::Acacia.Engine.Behavior.ILeafProvider", generated);
        Assert.Contains("void global::Acacia.Engine.Behavior.ILeafProvider.BindLeaves(global::Acacia.Engine.Behavior.LeafTable table)", generated);
        Assert.Contains("table.Condition(\"IsHungry\", this.IsHungry);", generated);
        Assert.Contains("table.Task(\"Attack\", this.Attack);", generated);
        Assert.Contains("table.Action(\"Roar\", this.Roar);", generated);
        Assert.Contains("public static readonly global::Acacia.Engine.Behavior.LeafCatalogEntry[] LeafCatalog", generated);
    }

    [Fact]
    public void NameOverride_UsesAttributeName()
    {
        string source = @"
partial class Brain
{
    [Condition(""hungry"")] public bool IsHungry() => true;
}
";
        string? generated = GeneratedSource(source);
        Assert.NotNull(generated);
        Assert.Contains("table.Condition(\"hungry\", this.IsHungry);", generated);
        Assert.DoesNotContain("\"IsHungry\"", generated);
    }

    [Fact]
    public void NamespacedClass_EmitsNamespace()
    {
        string source = @"
namespace Game.Ai
{
    partial class Brain
    {
        [Action] public void Roar() {}
    }
}
";
        string? generated = GeneratedSource(source);
        Assert.NotNull(generated);
        Assert.Contains("namespace Game.Ai", generated);
        Assert.Contains("partial class Brain", generated);
    }

    [Fact]
    public void ConditionWithWrongReturnType_ReportsAcacia201()
    {
        string source = @"
partial class Brain
{
    [Condition] public int IsHungry() => 0;
}
";
        var diagnostics = Diagnostics(source, "ACACIA201");
        Assert.Single(diagnostics);
        Assert.Contains("IsHungry", diagnostics[0].GetMessage());
        Assert.Contains("bool", diagnostics[0].GetMessage());
    }

    [Fact]
    public void TaskWithBoolReturn_ReportsAcacia201()
    {
        string source = @"
partial class Brain
{
    [Task] public bool Foo() => true;
}
";
        var diagnostics = Diagnostics(source, "ACACIA201");
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA201", diagnostics[0].Id);
        Assert.Contains("Foo", diagnostics[0].GetMessage());
        Assert.Contains("LayerStatus", diagnostics[0].GetMessage());
    }

    [Fact]
    public void ActionWithReturnValue_ReportsAcacia201()
    {
        string source = @"
partial class Brain
{
    [Action] public int Roar() => 0;
}
";
        var diagnostics = Diagnostics(source, "ACACIA201");
        Assert.Single(diagnostics);
        Assert.Contains("void", diagnostics[0].GetMessage());
    }

    [Fact]
    public void LeafWithParameters_ReportsAcacia201()
    {
        string source = @"
partial class Brain
{
    [Condition] public bool IsHungry(int level) => true;
}
";
        var diagnostics = Diagnostics(source, "ACACIA201");
        Assert.Single(diagnostics);
        Assert.Contains("parameterless", diagnostics[0].GetMessage());
    }

    [Fact]
    public void StaticLeaf_ReportsAcacia201()
    {
        string source = @"
partial class Brain
{
    [Action] public static void Roar() {}
}
";
        var diagnostics = Diagnostics(source, "ACACIA201");
        Assert.Single(diagnostics);
        Assert.Contains("non-static", diagnostics[0].GetMessage());
    }

    [Fact]
    public void DuplicateLeafName_ReportsAcacia202()
    {
        string source = @"
partial class Brain
{
    [Condition(""dup"")] public bool A() => true;
    [Task(""dup"")] public LayerStatus B() => LayerStatus.Success;
}
";
        var diagnostics = Diagnostics(source, "ACACIA202");
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA202", diagnostics[0].Id);
        Assert.Contains("dup", diagnostics[0].GetMessage());
        Assert.Contains("Brain", diagnostics[0].GetMessage());
    }

    [Fact]
    public void DuplicateMethodNameWithoutOverride_ReportsAcacia202()
    {
        // Two methods that resolve to the same default name across leaf kinds.
        string source = @"
partial class Brain
{
    [Condition(""Tick"")] public bool A() => true;
    [Action(""Tick"")] public void C() {}
}
";
        var diagnostics = Diagnostics(source, "ACACIA202");
        Assert.Single(diagnostics);
        Assert.Contains("Tick", diagnostics[0].GetMessage());
    }

    [Fact]
    public void NonPartialLeafClass_ReportsAcacia203()
    {
        string source = @"
class Brain
{
    [Condition] public bool IsHungry() => true;
}
";
        var diagnostics = Diagnostics(source, "ACACIA203");
        Assert.Single(diagnostics);
        Assert.Equal("ACACIA203", diagnostics[0].Id);
        Assert.Contains("Brain", diagnostics[0].GetMessage());
        Assert.Contains("partial", diagnostics[0].GetMessage());
    }

    [Fact]
    public void ClassWithoutLeafAttributes_EmitsNothing()
    {
        string source = @"
partial class Plain
{
    public bool NotALeaf() => true;
}
";
        Assert.Empty(Run(source).GetRunResult().Diagnostics);
        Assert.Null(GeneratedSource(source));
    }

    [Fact]
    public void InvalidLeaf_DoesNotEmitProvider()
    {
        string source = @"
partial class Brain
{
    [Task] public bool Foo() => true;
}
";
        // A signature error must suppress provider emission to avoid cascade errors.
        Assert.Null(GeneratedSource(source));
    }
}
