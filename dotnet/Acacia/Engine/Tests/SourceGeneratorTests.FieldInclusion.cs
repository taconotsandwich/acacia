using System.Collections.Immutable;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every generator picks serialized fields by one rule: instance fields that are not
/// readonly, public or <c>[SerializeField]</c>, not <c>[NonSerialized]</c>, decided per
/// declared field before the most-derived field of each name wins; a field declared in
/// another assembly counts only when public.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string HiddenFieldLibrary = """
        using System;
        using Acacia.Engine;

        namespace Library
        {
            [Serializable]
            public struct Stats
            {
                public int Shown;
                [SerializeField] internal int Hidden;
            }

            [Serializable]
            public sealed class Loadout
            {
                public int Shown;
                [SerializeField] internal int Hidden;
            }
        }
        """;

    [Fact]
    public void FieldInclusion_DataAssetBindsBaseFieldHiddenByNonSerializedField()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                public abstract class BaseData : AcaciaDataAsset
                {
                    public int Kept;
                    public int Value;
                }

                public sealed class Weapon : BaseData
                {
                    [NonSerialized] public new int Kept;
                    public new float Value;
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string manifest = Assert
            .Single(result.GeneratedSources, g => g.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
        JsonElement weapon = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "value:f32", "kept:i32" },
            weapon
                .GetProperty("fields")
                .EnumerateArray()
                .Select(field =>
                    field.GetProperty("name").GetString()
                    + ":"
                    + field.GetProperty("type").GetProperty("kind").GetString()
                )
        );
        GeneratorRunResult codecs = RunTreeCodecGenerator(
            source,
            out Compilation codecOutput,
            out ImmutableArray<Diagnostic> codecDiagnostics
        );
        AssertNoErrors(codecDiagnostics, codecOutput);
        string codec = Assert.Single(codecs.GeneratedSources).SourceText.ToString();
        Assert.Contains("((global::Game.BaseData)value).Kept", codec, StringComparison.Ordinal);
    }

    [Fact]
    public void FieldInclusion_DataAssetSkipsNonPublicFieldsOfAnotherAssembly()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public sealed class Weapon : AcaciaDataAsset
                {
                    public Library.Loadout Gear = new();
                }
            }
            """;

        GeneratorRunResult result = RunGeneratorWithLibrary(
            new TreeCodecGenerator(),
            HiddenFieldLibrary,
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string codec = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Matches(@"K_\d+ = \{ ""shown"" \};", codec);
        Assert.DoesNotContain("Hidden", codec, StringComparison.Ordinal);
    }

    [Fact]
    public void FieldInclusion_ScriptAggregateSkipsNonPublicFieldsOfAnotherAssembly()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public partial class Hero : AcaciaScript
                {
                    public Library.Stats Stats;
                }
            }
            """;

        GeneratorRunResult result = RunGeneratorWithLibrary(
            new BehaviourRegistrationGenerator(),
            HiddenFieldLibrary,
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        Assert.Equal(new[] { "Stats.Shown" }, EcsFieldNames(result, "fixedFields"));
    }

    [Fact]
    public void FieldInclusion_ScriptExcludesReadonlyFields()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public partial class Holder : AcaciaScript
                {
                    public readonly int Fixed;
                    public int Live;
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        Assert.Equal(new[] { "Live" }, EcsFieldNames(result, "fixedFields"));
    }

    [Fact]
    public void FieldInclusion_ScriptReportsSerializedFieldHiddenByNonSerializedField()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                public abstract partial class Mover : AcaciaScript
                {
                    public int Speed;
                }

                public partial class Runner : Mover
                {
                    [NonSerialized] public new int Speed;
                    public int Lane;
                }
            }
            """;

        RunBehaviourGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.Equal("ACACIA017", error.Id);
        string message = error.GetMessage();
        Assert.Contains("'Game.Runner'", message, StringComparison.Ordinal);
        Assert.Contains("'Speed' declared on 'Game.Mover'", message, StringComparison.Ordinal);
        Assert.Contains("on 'Game.Runner' hides it", message, StringComparison.Ordinal);
    }

    [Fact]
    public void FieldInclusion_WindowStateKeepsTheMostDerivedFieldOfEachName()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Editor.Windows;
            using Acacia.Engine.CompilerServices;

            namespace Probe
            {
                public abstract class BasePanel : EditorWindow
                {
                    public int Kept;
                    public int Value;
                }

                public sealed class Panel : BasePanel { public new int Value; }

                public static class Pins
                {
                    public static byte[] Save()
                    {
                        var panel = new Panel { Kept = 1, Value = 2 };
                        ((BasePanel)panel).Value = 3;
                        return TreeSerializer.Write(panel);
                    }
                }
            }
            """
        );

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Type pins = declared.Fixture.GetType("Probe.Pins", throwOnError: true)!;
            Dictionary<string, object> table = Serialization.BinaryValueReader.DecodeTable(
                (byte[])pins.GetMethod("Save")!.Invoke(null, null)!
            );
            Assert.Equal(new[] { "kept", "value" }, table.Keys.ToArray());
            Assert.Equal(2L, table["value"]);
        });
    }

    private static IEnumerable<string?> EcsFieldNames(GeneratorRunResult result, string section)
    {
        string manifest = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
        JsonElement type = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        return type.GetProperty(section)
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString())
            .ToArray();
    }
}
