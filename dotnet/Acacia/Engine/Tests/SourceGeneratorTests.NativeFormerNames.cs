using System.Collections.Immutable;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <c>[FormerlyNamed]</c> on a native script field reaches the ECS field manifest as the dotted
/// paths the field was stored under before, and the descriptor manifest as each level's own
/// former names. A former name another stored path of the script already claims is dropped.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void NativeFormerNames_ReachTheFieldAndDescriptorManifests()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace RenamedGame
            {
                [Serializable]
                public struct Vitals
                {
                    [FormerlyNamed("hp")] public int Health;
                    public int Armor;
                }

                public partial class RenamedScript : AcaciaScript
                {
                    [FormerlyNamed("Lvl", "Rank", "Old.Level")] public int Level;
                    [FormerlyNamed("Name")] public string Title = "";
                    [FormerlyNamed("Stats")] public Vitals Vitals;
                    [FormerlyNamed("Title")] public int Clash;
                    [FormerlyNamed("Vitals", "Energy")] public int Mana;
                }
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

        string manifestSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> fixedFields = FieldsByName(type.GetProperty("fixedFields"));
        Dictionary<string, JsonElement> dynamicFields = FieldsByName(type.GetProperty("dynamicFields"));

        Assert.Equal(new[] { "Lvl", "Rank" }, JsonStrings(fixedFields["Level"], "formerNames"));
        Assert.Equal(
            new[] { "Vitals.hp", "Stats.Health", "Stats.hp" },
            JsonStrings(fixedFields["Vitals.Health"], "formerNames")
        );
        Assert.Equal(new[] { "Stats.Armor" }, JsonStrings(fixedFields["Vitals.Armor"], "formerNames"));
        Assert.False(fixedFields["Clash"].TryGetProperty("formerNames", out _));
        Assert.Equal(new[] { "Energy" }, JsonStrings(fixedFields["Mana"], "formerNames"));
        Assert.Equal(new[] { "Name" }, JsonStrings(dynamicFields["Title"], "formerNames"));

        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptors = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        Dictionary<string, JsonElement> descriptorFields = FieldsByName(
            descriptors.RootElement.GetProperty("components")[0].GetProperty("fields")
        );

        Assert.Equal(new[] { "Lvl", "Rank" }, JsonStrings(descriptorFields["Level"], "formerNames"));
        Assert.Equal(new[] { "Name" }, JsonStrings(descriptorFields["Title"], "formerNames"));
        Assert.Equal(new[] { "Stats" }, JsonStrings(descriptorFields["Vitals"], "formerNames"));
        Assert.False(descriptorFields["Clash"].TryGetProperty("formerNames", out _));
        Assert.Equal(new[] { "Energy" }, JsonStrings(descriptorFields["Mana"], "formerNames"));
        Dictionary<string, JsonElement> vitals = FieldsByName(
            descriptorFields["Vitals"].GetProperty("ty").GetProperty("fields")
        );
        Assert.Equal(new[] { "hp" }, JsonStrings(vitals["Health"], "formerNames"));
        Assert.False(vitals["Armor"].TryGetProperty("formerNames", out _));
    }

    [Fact]
    public void NativeFormerNames_ReachAggregateLeavesAndReferenceTypeFields()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace RenamedGame
            {
                [Serializable]
                public struct Inner
                {
                    [FormerlyNamed("Amount")] public int Value;
                }

                [Serializable]
                public struct Entry
                {
                    [FormerlyNamed("Old")] public Inner Nested;
                    public int Count;
                    [FormerlyNamed("Count")] public int Total;
                }

                public interface IAbility
                {
                }

                [Serializable]
                public sealed class Ability : IAbility
                {
                    [FormerlyNamed("Strength")] public int Power;
                    [FormerlyNamed("Charges")] public List<int> Levels = new List<int>();
                }

                public partial class RenamedListScript : AcaciaScript
                {
                    public List<Entry> Entries = new List<Entry>();
                    [Reference] public IAbility Ability;
                }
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

        string manifestSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement script = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> leaves = script
            .GetProperty("dynamicFields")
            .EnumerateArray()
            .Single(field => field.GetProperty("name").GetString() == "Entries")
            .GetProperty("elementLayout")
            .EnumerateArray()
            .ToDictionary(leaf => leaf.GetProperty("path").GetString()!);

        Assert.Equal(
            new[] { "Nested.Amount", "Old.Value", "Old.Amount" },
            JsonStrings(leaves["Nested.Value"], "formerNames")
        );
        Assert.False(leaves["Count"].TryGetProperty("formerNames", out _));
        Assert.False(leaves["Total"].TryGetProperty("formerNames", out _));

        JsonElement ability = Assert.Single(manifest.RootElement.GetProperty("referenceTypes").EnumerateArray());
        Assert.Equal(
            new[] { "Strength" },
            JsonStrings(FieldsByName(ability.GetProperty("fixedFields"))["Power"], "formerNames")
        );
        Assert.Equal(
            new[] { "Charges" },
            JsonStrings(FieldsByName(ability.GetProperty("dynamicFields"))["Levels"], "formerNames")
        );
    }

    private static Dictionary<string, JsonElement> FieldsByName(JsonElement fields) =>
        fields.EnumerateArray().ToDictionary(field => field.GetProperty("name").GetString()!);
}
