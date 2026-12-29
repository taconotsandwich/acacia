using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every script gets a value-tree root over the fields its reload snapshot stores: the
/// serialized fields native storage does not keep, so only bare assets today.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void TreeCodecs_ScriptRootCoversTheFieldsTheReloadStores()
    {
        const string source = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Rendering;

            namespace Game
            {
                public partial class Sidekick : AcaciaScript
                {
                    public float Loyalty;
                }

                public partial class Hero : AcaciaScript
                {
                    public int Level;
                    public string Title = "";
                    public List<int> Slots = new();
                    public AssetRef<TextureAsset> Portrait;
                    public Sidekick? Buddy;
                    public TextureAsset? Icon;
                    [SerializeField] private TextureAsset? _spare;
                }
            }
            """;

        GeneratorRunResult result = RunTreeCodecGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string codec = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("TreeSerializer.Register<global::Game.Hero>(", codec, StringComparison.Ordinal);
        Assert.Contains("TreeSerializer.Register<global::Game.Sidekick>(", codec, StringComparison.Ordinal);
        Assert.Matches(@"K_\d+ = \{ ""icon"", ""spare"" \};", codec);
        Assert.Matches(@"K_\d+ = Array\.Empty<string>\(\);", codec);
        Assert.Contains(
            "ScriptSerializer.LoadedAsset<global::Acacia.Engine.Rendering.TextureAsset>(v)",
            codec,
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void BehaviourGenerator_AssetRefToDataAsset_CompilesWithoutErrors()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public sealed class WeaponData : AcaciaDataAsset
                {
                    public int Damage;
                }

                public partial class Hero : AcaciaScript
                {
                    public AssetRef<WeaponData> Weapon;
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string manifest = Assert
            .Single(result.GeneratedSources, g => g.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        string json = ExtractGeneratedConstString(manifest, "Json");
        Assert.Contains("\"name\":\"Weapon\"", json, StringComparison.Ordinal);
        Assert.Contains("\"rustType\":\"[u8; 16]\"", json, StringComparison.Ordinal);
        Assert.Contains("\"typeTag\":17", json, StringComparison.Ordinal);
    }
}
