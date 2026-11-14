using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The generators share one C# string escaper, which keeps any text a literal, and one
/// set of collection checks, which accept only the framework's own collection types.
/// </summary>
public partial class SourceGeneratorTests
{
    private const char LineSeparator = '\u2028';

    [Fact]
    public void SharedHelpers_MorphTargetNameWithLineSeparatorCompiles()
    {
        string descriptor = LapwingHeadDescriptor.Replace("vrc.v_ih", "vrc.v" + LineSeparator + "ih", StringComparison.Ordinal);

        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            out Compilation output,
            new InMemoryAdditionalText("/tmp/LapwingHead.acaciadata", descriptor));

        Assert.Empty(result.Diagnostics);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.DoesNotContain(LineSeparator, source);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
    }

    [Fact]
    public void SharedHelpers_FieldAttributeTextWithLineSeparatorCompiles()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public partial class Mover : AcaciaScript
                {
                    [Tooltip("first\u2028second")] public float Speed;
                }
            }
            """;

        RunBehaviourGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
    }

    [Fact]
    public void SharedHelpers_WindowStateRejectsListDeclaredOutsideTheFramework()
    {
        EditorFixture fixture = RunEditorGenerator("""
            using Acacia.Editor.Windows;

            namespace System.Collections.Generic
            {
                public sealed class List<T> { }
            }

            namespace Probe
            {
                public sealed class Panel : EditorWindow { public System.Collections.Generic.List<int> Items = new(); }
            }
            """);

        Diagnostic error = Assert.Single(fixture.Errors, diagnostic => diagnostic.Id == "ACASER001");
        Assert.Contains("'System.Collections.Generic.List<int>'", error.GetMessage(), StringComparison.Ordinal);
        Assert.Contains("must be [Serializable]", error.GetMessage(), StringComparison.Ordinal);
    }
}
