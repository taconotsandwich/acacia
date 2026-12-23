using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class TestRegistrationGeneratorTests
{
    [Fact]
    public void GeneratedParameterizedCasesExecuteSetupBodyAndTeardownWithoutReflectionDispatch()
    {
        const string source = """
            using System.Threading.Tasks;
            using Acacia.Testing;
            public sealed class CounterTests {
                private int count;
                [BeforeEach] public void Setup() { count = 2; }
                [AcaciaTest(Fixture = "counter.acacia", Plan = "duel", Instance = "client", Tags = new[] { "smoke" })]
                [TestCase(3)] [TestCase(7)] [Covers("counter.increment")]
                public Task Increments(TestContext context, int amount) {
                    count += amount;
                    Expect.Equal(amount + 2, count);
                    return Task.CompletedTask;
                }
                [AfterEach] public void Teardown() { Expect.IsTrue(count > 2); }
            }
            """;
        var (compilation, diagnostics) = Generate(source);
        Assert.DoesNotContain(diagnostics, item => item.Severity == DiagnosticSeverity.Error);
        using var stream = new MemoryStream();
        var emitted = compilation.Emit(stream, cancellationToken: Xunit.TestContext.Current.CancellationToken);
        Assert.True(emitted.Success, string.Join("\n", emitted.Diagnostics));
        stream.Position = 0;
        var loadContext = new AssemblyLoadContext("GeneratedTestCases", isCollectible: true);
        try
        {
            Assembly assembly = loadContext.LoadFromStream(stream);
            Type module = assembly.GetCustomAttribute<TestModuleAttribute>()!.ModuleType;
            var getCases = module.GetMethod("GetTests")!.CreateDelegate<Func<TestCaseDefinition[]>>();
            TestCaseDefinition[] cases = getCases();
            Assert.Equal(2, cases.Length);
            foreach (TestCaseDefinition definition in cases)
            {
                Assert.Equal("counter.acacia", definition.Descriptor.Options.Fixture);
                Assert.Equal("duel", definition.Descriptor.Options.Plan);
                Assert.Equal("client", definition.Descriptor.Options.Instance);
                Assert.Equal(["counter.increment"], definition.Descriptor.Covers);
                var execution = new TestExecution(definition, TestExecutionTests.Context());
                execution.Start();
                Assert.Equal("passed", execution.Status);
            }
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void AsyncVoidTestsAreRejectedBeforeTheyCanLoseFailures()
    {
        var (_, diagnostics) = Generate(
            """
            using Acacia.Testing;
            public static class BrokenTests {
                [AcaciaTest] public static async void LosesErrors() { await System.Threading.Tasks.Task.Yield(); }
            }
            """
        );
        Assert.Contains(diagnostics, item => item.Id == "ACACIA601" && item.GetMessage().Contains("async void"));
    }

    [Fact]
    public void TestClassWithProtectedInternalConstructorIsAccepted()
    {
        var (compilation, diagnostics) = Generate(
            """
            using System.Threading.Tasks;
            using Acacia.Testing;
            public sealed class ProtectedCtorTests {
                protected internal ProtectedCtorTests() { }
                [AcaciaTest] public Task Runs(TestContext context) => Task.CompletedTask;
            }
            """
        );
        Assert.DoesNotContain(diagnostics, item => item.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(compilation.GetDiagnostics(Xunit.TestContext.Current.CancellationToken), item =>
            item.Severity == DiagnosticSeverity.Error
        );
    }

    private static (Compilation Compilation, ImmutableArray<Diagnostic> Diagnostics) Generate(string source)
    {
        MetadataReference[] references =
        [
            .. TrustedPlatformReferences.Framework,
            MetadataReference.CreateFromFile(typeof(TestContext).Assembly.Location),
            MetadataReference.CreateFromFile(typeof(Engine.World).Assembly.Location),
        ];
        var compilation = CSharpCompilation.Create(
            "GeneratedTests_" + Guid.NewGuid().ToString("N"),
            [CSharpSyntaxTree.ParseText(source, path: "tests/CounterTests.cs")],
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            generators: [new TestRegistrationGenerator().AsSourceGenerator()],
            optionsProvider: new TestOptionsProvider()
        );
        driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out var diagnostics);
        return (output, diagnostics);
    }

    private sealed class TestOptionsProvider : AnalyzerConfigOptionsProvider
    {
        public override AnalyzerConfigOptions GlobalOptions { get; } = new Options();

        public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => GlobalOptions;

        public override AnalyzerConfigOptions GetOptions(AdditionalText textFile) => GlobalOptions;
    }

    private sealed class Options : AnalyzerConfigOptions
    {
        public override bool TryGetValue(string key, out string value)
        {
            value = "true";
            return key is "build_property.AcaciaTestAssembly" or "build_property.AcaciaTestEntryAssembly";
        }
    }
}
