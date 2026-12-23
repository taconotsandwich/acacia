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
            using Acacia.Engine.Behavior;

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

    private const string ProtectedWovenBaseLibrary = """
        using Acacia.Engine;
        using Acacia.Engine.CompilerServices;

        [assembly: AcaciaInheritableField(typeof(Library.TickingBase), "_tickInterval", 0, true, "1", null)]

        namespace Library
        {
            // The shape the weaver leaves: a protected property in place of a protected field.
            public abstract class TickingBase : AcaciaScript
            {
                protected uint _tickInterval { get; set; }
            }
        }
        """;

    [Fact]
    public void A_constructor_cannot_write_a_woven_field_inherited_from_another_assembly()
    {
        const string userCode = """
            namespace Game;

            public sealed partial class EagerBrain : Library.TickingBase
            {
                public EagerBrain()
                {
                    _tickInterval = 5;
                }
            }
            """;

        RunBehaviourGeneratorWithImages(
            userCode,
            new[] { CompileLibraryImage("ProtectedBaseLibrary", ProtectedWovenBaseLibrary) },
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Diagnostic write = Assert.Single(diagnostics, diagnostic => diagnostic.Id == "ACACIA007");
        Assert.Contains("_tickInterval", write.GetMessage());
    }

    [Fact]
    public void A_brain_cannot_name_the_serialized_fields_of_its_base()
    {
        const string userCode = """
            using Acacia.Engine.Behavior;

            namespace Game;

            public sealed partial class SpeedyBrain : AgentBrain
            {
                public void Hurry() => _tickInterval = 5;
            }
            """;

        RunBehaviourGenerator(userCode, out Compilation outputCompilation, out _);

        Assert.Contains(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Id == "CS0103"
        );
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

    [Fact]
    public void A_private_field_of_a_base_in_this_assembly_keeps_its_slot_in_the_script_layout()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game;

            public abstract class SharedBase : AcaciaScript
            {
                [SerializeField]
                private int _health = 7;

                [SerializeField]
                private float _speed;

                public int Open;
            }

            public sealed partial class Concrete : SharedBase
            {
                public int Own;
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, outputCompilation);
        string inherited = GeneratedSource(result, InheritedFieldsSource);
        Assert.Contains("typeof(global::Game.SharedBase), \"_health\", 0, true, \"7\"", inherited);
        Assert.Contains("typeof(global::Game.SharedBase), \"_speed\", 1, false, ", inherited);

        using JsonDocument manifest = EcsManifestDocument(result);
        JsonElement concrete = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(new[] { "_health", "_speed", "Open", "Own" }, FixedFieldNames(concrete));
        JsonElement health = concrete.GetProperty("fixedFields")[0];
        Assert.True(health.GetProperty("hasInitializer").GetBoolean());
        Assert.Equal(7, health.GetProperty("defaultValue").GetInt32());
        Assert.Equal(
            new[] { "Open", "Own", "_health", "_speed" },
            FieldNames(DescriptorDocument(result)).Order(StringComparer.Ordinal)
        );
    }

    [Fact]
    public void A_script_cannot_name_the_private_field_of_its_base_in_this_assembly()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game;

            public abstract class SharedBase : AcaciaScript
            {
                [SerializeField]
                private int _health = 7;
            }

            public sealed partial class Concrete : SharedBase
            {
                public void Heal() => _health = 9;
            }
            """;

        RunBehaviourGenerator(userCode, out Compilation outputCompilation, out _);

        Assert.Contains(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Id == "CS0122"
        );
    }

    private const string PrivateWovenBaseLibrary = """
        using Acacia.Engine;
        using Acacia.Engine.CompilerServices;

        [assembly: AcaciaInheritableField(typeof(Library.SharedBase), "_health", 0, true, "7", null)]
        [assembly: AcaciaInheritableField(typeof(Library.SharedBase), "_speed", 1, false, "0", null)]

        namespace Library
        {
            // The shape the weaver leaves: a private property in place of each private field.
            public abstract class SharedBase : AcaciaScript
            {
                private int _health { get; set; }

                private float _speed { get; set; }
            }
        }
        """;

    [Fact]
    public void A_private_woven_field_of_a_base_in_another_assembly_keeps_its_slot_in_the_script_layout()
    {
        const string userCode = """
            namespace Game;

            public sealed partial class Concrete : Library.SharedBase
            {
                public int Own;
            }
            """;

        GeneratorRunResult result = RunBehaviourGeneratorWithImages(
            userCode,
            new[] { CompileLibraryImage("PrivateBaseLibrary", PrivateWovenBaseLibrary) },
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, outputCompilation);
        using JsonDocument manifest = EcsManifestDocument(result);
        JsonElement concrete = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(new[] { "_health", "_speed", "Own" }, FixedFieldNames(concrete));
        JsonElement health = concrete.GetProperty("fixedFields")[0];
        Assert.True(health.GetProperty("hasInitializer").GetBoolean());
        Assert.Equal(7, health.GetProperty("defaultValue").GetInt32());
        Assert.Equal(
            new[] { "Own", "_health", "_speed" },
            FieldNames(DescriptorDocument(result)).Order(StringComparer.Ordinal)
        );
    }

    [Fact]
    public void A_script_cannot_name_the_private_woven_field_of_its_base_in_another_assembly()
    {
        const string userCode = """
            namespace Game;

            public sealed partial class Concrete : Library.SharedBase
            {
                public void Heal() => _health = 9;
            }
            """;

        RunBehaviourGeneratorWithImages(
            userCode,
            new[] { CompileLibraryImage("PrivateBaseLibrary", PrivateWovenBaseLibrary) },
            out Compilation outputCompilation,
            out _
        );

        Assert.Contains(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Id == "CS0103"
        );
    }

    private static string?[] FieldNames(JsonDocument descriptor)
    {
        return descriptor
            .RootElement.GetProperty("components")
            .EnumerateArray()
            .Single()
            .GetProperty("fields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString())
            .ToArray();
    }

    private static JsonDocument DescriptorDocument(GeneratorRunResult result) =>
        JsonDocument.Parse(
            ExtractGeneratedPropertyString(
                GeneratedSource(result, "GeneratedDescriptorManifest.g.cs"),
                "DescriptorManifestJson"
            )
        );

    private static string?[] FixedFieldNames(JsonElement type)
    {
        return type.GetProperty("fixedFields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString())
            .ToArray();
    }
}
