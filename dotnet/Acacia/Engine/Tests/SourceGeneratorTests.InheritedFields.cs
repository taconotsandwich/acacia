using System.Collections.Immutable;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string InheritedFieldsSource = "GeneratedInheritableFields.g.cs";

    [Fact]
    public void A_script_starts_with_its_woven_base_in_another_assembly_and_keeps_the_defaults()
    {
        const string userCode = """
            using Acacia.Engine.Gameplay;

            namespace Game;

            public sealed partial class DerivedBrain : AgentBrain
            {
                public int Own;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        using JsonDocument manifest = JsonDocument.Parse(
            ExtractGeneratedConstString(GeneratedSource(result, "GeneratedEcsFieldManifest.g.cs"), "Json")
        );
        JsonElement[] fixedFields = Assert
            .Single(manifest.RootElement.GetProperty("types").EnumerateArray())
            .GetProperty("fixedFields")
            .EnumerateArray()
            .ToArray();
        Assert.Equal(
            new[] { "_graph", "_clock", "_tickInterval", "_pausePolicy", "Own" },
            fixedFields.Select(field => field.GetProperty("name").GetString())
        );
        Assert.True(fixedFields[2].GetProperty("hasInitializer").GetBoolean());
        Assert.Equal(1u, fixedFields[2].GetProperty("defaultValue").GetUInt32());

        using JsonDocument descriptor = JsonDocument.Parse(
            ExtractGeneratedPropertyString(
                GeneratedSource(result, "GeneratedDescriptorManifest.g.cs"),
                "DescriptorManifestJson"
            )
        );
        Dictionary<string, JsonElement> descriptorFields = Assert
            .Single(descriptor.RootElement.GetProperty("components").EnumerateArray())
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal("assetRef", descriptorFields["_graph"].GetProperty("ty").GetProperty("kind").GetString());
        Assert.Equal("1", descriptorFields["_tickInterval"].GetProperty("defaultValue").GetRawText());
    }

    [Fact]
    public void A_constructor_cannot_write_a_woven_field_inherited_from_another_assembly()
    {
        const string userCode = """
            using Acacia.Engine.Gameplay;

            namespace Game;

            public sealed partial class EagerBrain : AgentBrain
            {
                public EagerBrain()
                {
                    _tickInterval = 5;
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic write = Assert.Single(diagnostics, diagnostic => diagnostic.Id == "ACACIA007");
        Assert.Contains("_tickInterval", write.GetMessage());
    }

    [Fact]
    public void A_public_abstract_base_is_described_for_scripts_in_other_assemblies()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game;

            public abstract class SharedBase : AcaciaScript
            {
                public int Health = 7;

                [SerializeField]
                protected float Speed;
            }

            public sealed partial class Concrete : SharedBase
            {
                public int Own;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(userCode, out _, out _);

        string inherited = GeneratedSource(result, InheritedFieldsSource);
        Assert.Contains("typeof(global::Game.SharedBase), \"Health\", 0, true, \"7\"", inherited);
        Assert.Contains("typeof(global::Game.SharedBase), \"Speed\", 1, false, ", inherited);
        Assert.DoesNotContain("Game.Concrete", inherited);

        using JsonDocument bases = JsonDocument.Parse(ExtractGeneratedConstString(inherited, "InheritableBasesJson"));
        JsonElement entry = Assert.Single(bases.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.SharedBase", entry.GetProperty("fullName").GetString());
        Assert.Equal(new[] { "Health", "Speed" }, FixedFieldNames(entry));

        using JsonDocument manifest = JsonDocument.Parse(
            ExtractGeneratedConstString(GeneratedSource(result, "GeneratedEcsFieldManifest.g.cs"), "Json")
        );
        JsonElement concrete = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(new[] { "Health", "Speed", "Own" }, FixedFieldNames(concrete));
    }

    [Fact]
    public void An_abstract_base_with_state_outside_the_fixed_blob_is_not_described()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game;

            public abstract class LabelledBase : AcaciaScript
            {
                public int Health;
                public string Label = "";
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(userCode, out _, out _);

        Assert.DoesNotContain(result.GeneratedSources, source => source.HintName == InheritedFieldsSource);
    }

    private static string?[] FixedFieldNames(JsonElement type)
    {
        return type.GetProperty("fixedFields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString())
            .ToArray();
    }
}
