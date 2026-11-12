using System.Collections.Immutable;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every generator that writes <c>new T()</c> applies one constructor rule: a struct
/// always passes; a class needs a parameterless constructor the generated code can
/// call, so a constructor internal to another assembly does not count and a
/// <c>protected internal</c> one in the same assembly does.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string InternalConstructorLibrary = """
        using System;

        namespace Library
        {
            [Serializable]
            public sealed class Settings
            {
                internal Settings() { }
                public int Volume;
            }
        }
        """;

    [Fact]
    public void ConstructorRule_DataAssetLoadsNestedClassWithInternalConstructor()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                [Serializable]
                public sealed class Upgrade { internal Upgrade() { } public int Level; }

                public sealed class Weapon : AcaciaData
                {
                    public Upgrade Next = new();
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
        string manifest = Assert.Single(result.GeneratedSources, g => g.HintName == "DataAssetManifest.g.cs").SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
        JsonElement weapon = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "Next" },
            weapon.GetProperty("fields").EnumerateArray().Select(field => field.GetProperty("name").GetString()));

        GeneratorRunResult codecs = RunTreeCodecGenerator(source, out Compilation codecOutput, out ImmutableArray<Diagnostic> codecDiagnostics);

        AssertNoErrors(codecDiagnostics, codecOutput);
        Assert.Contains(
            "static () => new global::Game.Upgrade()",
            Assert.Single(codecs.GeneratedSources).SourceText.ToString(),
            StringComparison.Ordinal);
    }

    [Fact]
    public void ConstructorRule_PersistenceAcceptsProtectedInternalConstructor()
    {
        const string source = """
            using System;
            using Acacia.Engine.Persistence;

            namespace Game
            {
                [Serializable]
                public sealed class Video { protected internal Video() { } public int Width; }

                [System.Serializable, Options]
                public partial class GameOptions { public Video Display = new(); }
            }
            """;

        RunPersistenceGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
    }

    [Fact]
    public void ConstructorRule_PersistenceRejectsConstructorInternalToAnotherAssembly()
    {
        const string source = """
            using Acacia.Engine.Persistence;

            namespace Game
            {
                [System.Serializable, Options]
                public partial class GameOptions { public Library.Settings Audio; }
            }
            """;

        RunGeneratorWithLibrary(
            new PersistenceGenerator(),
            InternalConstructorLibrary,
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.Equal("ACASER001", error.Id);
        Assert.Contains("Field 'Audio' on 'Game.GameOptions'", error.GetMessage(), StringComparison.Ordinal);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
    }

    [Fact]
    public void ConstructorRule_ScriptAggregateNeedsCallableConstructor()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                [Serializable]
                public sealed class Stats { private Stats() { } public int Value; }

                public partial class Hero : AcaciaScript
                {
                    public Stats Current;
                    public Library.Settings Audio;
                }
            }
            """;

        RunGeneratorWithLibrary(
            new BehaviourRegistrationGenerator(),
            InternalConstructorLibrary,
            source,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        string[] messages = diagnostics
            .Where(d => d.Id == "ACACIA009")
            .Select(d => d.GetMessage())
            .Order(StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(2, messages.Length);
        Assert.Contains("'Audio'", messages[0], StringComparison.Ordinal);
        Assert.Contains("'Current'", messages[1], StringComparison.Ordinal);
        Assert.All(messages, message => Assert.Contains("without a parameterless constructor", message, StringComparison.Ordinal));
    }

    [Fact]
    public void ConstructorRule_WindowGraphTypeNeedsAccessibleConstructor()
    {
        EditorFixture fixture = RunEditorGenerator("""
            using System;
            using Acacia.Editor.Windows;

            namespace Probe
            {
                [Serializable]
                public sealed class Node { private Node() { } public int Value; }

                public sealed class Panel : EditorWindow { public Node Head; }
            }
            """);

        Diagnostic error = Assert.Single(fixture.Errors);
        Assert.Equal("ACASER001", error.Id);
        Assert.Contains("Field 'Head' on 'Probe.Panel' uses 'Probe.Node', which editor window state cannot store", error.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("needs an accessible parameterless constructor", error.GetMessage(), StringComparison.Ordinal);
    }

    private static void AssertNoErrors(ImmutableArray<Diagnostic> diagnostics, Compilation output)
    {
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
    }

    /// <summary>
    /// Runs <paramref name="generator"/> on <paramref name="userCode"/> that references an
    /// assembly built from <paramref name="librarySource"/>. The library is referenced as a
    /// compilation, the way the IDE references a project, so its internal members are
    /// visible to the generator without being accessible to the consumer.
    /// </summary>
    private static GeneratorRunResult RunGeneratorWithLibrary(
        IIncrementalGenerator generator,
        string librarySource,
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        CSharpCompilation library = CSharpCompilation.Create(
            "ExternalLibrary",
            new[] { CSharpSyntaxTree.ParseText(librarySource) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));
        Assert.DoesNotContain(
            library.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "LibraryConsumer",
            new[] { CSharpSyntaxTree.ParseText(userCode) },
            PlatformReferences().Append(library.ToMetadataReference()),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new[] { generator.AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }
}
