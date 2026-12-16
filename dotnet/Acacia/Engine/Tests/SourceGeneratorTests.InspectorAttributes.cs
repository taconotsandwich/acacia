using System.Collections.Immutable;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    /// <summary>
    /// A project's own <c>InspectorAttribute</c> subclass reaches the field
    /// descriptor by its descriptor key with its constructor and named
    /// arguments; an attribute outside that base does not.
    /// </summary>
    [Fact]
    public void CustomInspectorAttribute_ReachesFieldDescriptor()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class RangeSliderAttribute : InspectorAttribute
                {
                    public RangeSliderAttribute(float min, float max) { Min = min; Max = max; }
                    public float Min { get; }
                    public float Max { get; }
                    public float Step { get; set; }
                }

                public sealed class SecretAttribute : InspectorAttribute { }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class NoteAttribute : Attribute { }

                public partial class Turret : AcaciaScript
                {
                    [Tooltip("Degrees per second.")]
                    [RangeSlider(0f, 90f, Step = 0.5f)]
                    public float turn_rate;
                    [Secret]
                    [Note]
                    public string code = "";
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptor = JsonDocument.Parse(
            ExtractGeneratedConstString(descriptorSource, "DescriptorManifestJsonLiteral")
        );
        JsonElement turret = Assert.Single(
            descriptor.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "Turret"
        );
        string Attributes(string field) =>
            JsonSerializer.Serialize(
                Assert
                    .Single(turret.GetProperty("fields").EnumerateArray(), candidate =>
                        candidate.GetProperty("name").GetString() == field
                    )
                    .GetProperty("attributes")
            );

        Assert.Equal(
            "[{\"name\":\"Tooltip\",\"arguments\":{\"text\":\"Degrees per second.\"}},"
                + "{\"name\":\"script://GameAssembly/MyGame.RangeSliderAttribute\","
                + "\"arguments\":{\"min\":0.0,\"max\":90.0,\"Step\":0.5}}]",
            Attributes("turn_rate")
        );
        Assert.Equal(
            "[{\"name\":\"script://GameAssembly/MyGame.SecretAttribute\",\"arguments\":null}]",
            Attributes("code")
        );
    }
}
