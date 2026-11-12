using System.Collections.Immutable;
using System.Text.RegularExpressions;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Generated member names derived from type names must stay distinct for distinct
/// types: <c>A.B_C</c> and <c>A_B.C</c> used to collapse to one name.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void MangledNames_ScriptDeserializersStayDistinctAndCompile()
    {
        const string source = """
            using Acacia.Engine;

            namespace A
            {
                public partial class B_C : AcaciaScript { public int Value; }
            }

            namespace A.B
            {
                public partial class C : AcaciaScript { public int Value; }
            }

            namespace A_B
            {
                public partial class C : AcaciaScript { public int Value; }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
        string serializer = Assert.Single(result.GeneratedSources, g => g.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.Equal(3, DistinctDefinitions(serializer, "DeserializeFields_"));
    }

    [Fact]
    public void MangledNames_DataAssetNestedPopulatorsStayDistinctAndCompile()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace A
            {
                public sealed class B_C { public int Value; }
            }

            namespace A_B
            {
                public sealed class C { public int Value; }
            }

            namespace Game
            {
                public sealed class Holder : AcaciaData
                {
                    public A.B_C First = new();
                    public A_B.C Second = new();
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
        string registration = Assert.Single(result.GeneratedSources, g => g.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Equal(2, DistinctDefinitions(registration, "__PopulateNested_"));
    }

    [Fact]
    public void MangledNames_MaterialHintNamesStayDistinct()
    {
        const string first = """
            type = "acacia.material.materialshader"
            managed_type = "A.B_C"
            """;
        const string second = """
            type = "acacia.material.materialshader"
            managed_type = "A_B.C"
            """;

        GeneratorRunResult result = RunMaterialGenerator(
            new InMemoryAdditionalText("/tmp/first.acaciadata", first),
            new InMemoryAdditionalText("/tmp/second.acaciadata", second),
            out Compilation output,
            out _);

        Assert.Null(result.Exception);
        Assert.Equal(2, result.GeneratedSources.Length);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            d => d.Severity == DiagnosticSeverity.Error);
    }

    /// <summary>How many distinct <c>private static</c> methods named <paramref name="prefix"/>... <paramref name="source"/> defines.</summary>
    private static int DistinctDefinitions(string source, string prefix) =>
        Regex.Matches(source, "private static [^\\n(]*?\\b(" + Regex.Escape(prefix) + "\\w*)\\(")
            .Select(match => match.Groups[1].Value)
            .Distinct(StringComparer.Ordinal)
            .Count();
}
