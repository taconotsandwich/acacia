using Acacia.Engine.CompilerServices;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// <summary>
    /// The engine's own scripts, such as <c>TimelinePlayer</c> and the cameras, are
    /// registered by the engine's internal generated registration, which only the game's
    /// bootstrap can reach for them. Every path the bootstrap takes registers them beside
    /// the game's own scripts: before the native field map is paired, as managed
    /// factories when no native host is present, and in the serializers a reload uses.
    /// </summary>
    [Fact]
    public void EntryBootstrap_RegistersTheEngineScriptsOnEveryPath()
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "EngineScriptsBootstrapTest",
            new[]
            {
                CSharpSyntaxTree.ParseText(
                    "namespace MyGame { public class Player : Acacia.Engine.AcaciaScript { } }",
                    cancellationToken: TestContext.Current.CancellationToken
                ),
            },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            }
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out _,
            TestContext.Current.CancellationToken
        );

        // Only this generator runs, so the data registration another generator writes is
        // missing; the engine entries the bootstrap calls must still resolve.
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
            && diagnostic.GetMessage().Contains("RegisterEngineScript", StringComparison.Ordinal)
        );
        string source = Assert
            .Single(Assert.Single(driver.GetRunResult().Results).GeneratedSources, generated =>
                generated.HintName == "GeneratedRuntimeBootstrap.g.cs"
            )
            .SourceText.ToString();

        string native = Between(source, "internal static int InitializeForAcaciaHostManaged()", "else");
        AssertInOrder(
            native,
            "ScriptRegistration.RegisterAll();",
            "ScriptRuntime.RegisterEngineScripts();",
            "ScriptRuntime.LoadFieldMapForRegisteredScripts();"
        );
        string hostManaged = Between(source, "internal static int InitializeForAcaciaHostManaged()", "catch");
        AssertInOrder(
            hostManaged,
            "else",
            "ScriptRegistration.RegisterManagedFactories();",
            "ScriptRuntime.RegisterEngineScriptFactories();",
            "GeneratedScriptSerializer.Register();",
            "ScriptRuntime.RegisterEngineScriptSerializers();"
        );
        AssertInOrder(
            Between(source, "internal static int InitializeForAcaciaBrowserHostManaged()", "catch"),
            "ScriptRegistration.RegisterAll();",
            "ScriptRuntime.RegisterEngineScripts();",
            "ScriptRuntime.CommitScriptRegistration();",
            "GeneratedScriptSerializer.Register();",
            "ScriptRuntime.RegisterEngineScriptSerializers();"
        );
        AssertInOrder(
            source[source.IndexOf("private static void InitializeManagedOnly()", StringComparison.Ordinal)..],
            "ScriptRegistration.RegisterManagedFactories();",
            "ScriptRuntime.RegisterEngineScriptFactories();",
            "GeneratedScriptSerializer.Register();",
            "ScriptRuntime.RegisterEngineScriptSerializers();"
        );
    }

    /// <summary>The entry the bootstrap calls makes an engine script creatable by its name.</summary>
    [Fact]
    public void EngineScriptFactories_MakeTheTimelinePlayerCreatableByName()
    {
        ScriptRuntime.RegisterEngineScriptFactories();

        Assert.True(
            ScriptRuntime.TryCreateScriptByName(
                typeof(Timeline.TimelinePlayer).FullName!,
                out ulong typeId,
                out _,
                out AcaciaScript? created
            )
        );
        Assert.NotEqual(0UL, typeId);
        Assert.IsType<Timeline.TimelinePlayer>(created);
    }

    private static string Between(string source, string start, string end)
    {
        int from = source.IndexOf(start, StringComparison.Ordinal);
        Assert.True(from >= 0, $"missing {start}");
        int to = source.IndexOf(end, from + start.Length, StringComparison.Ordinal);
        Assert.True(to > from, $"missing {end} after {start}");
        return source[from..to];
    }

    private static void AssertInOrder(string source, params string[] calls)
    {
        int position = 0;
        foreach (string call in calls)
        {
            int found = source.IndexOf(call, position, StringComparison.Ordinal);
            Assert.True(found >= 0, $"{call} is missing or out of order in:{System.Environment.NewLine}{source}");
            position = found + call.Length;
        }
    }
}
