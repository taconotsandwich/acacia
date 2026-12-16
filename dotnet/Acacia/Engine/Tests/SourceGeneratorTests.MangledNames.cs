using System.Collections.Immutable;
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
    public void MangledNames_ScriptSerializerKeepsEachTypeDistinctAndCompiles()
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
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string serializer = Assert
            .Single(result.GeneratedSources, g => g.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        foreach (string type in new[] { "global::A.B_C", "global::A.B.C", "global::A_B.C" })
            Assert.Contains($"TreeSerializer.WriteTable(({type})instance)", serializer, StringComparison.Ordinal);
    }
}
