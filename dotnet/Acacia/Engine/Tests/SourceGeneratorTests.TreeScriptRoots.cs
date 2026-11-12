using System.Collections.Immutable;
using System.Text.RegularExpressions;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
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

        GeneratorRunResult result = RunTreeCodecGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
        string codec = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("TreeSerializer.Register<global::Game.Hero>(", codec, StringComparison.Ordinal);
        Assert.Contains("TreeSerializer.Register<global::Game.Sidekick>(", codec, StringComparison.Ordinal);
        Assert.Matches(@"K_\d+ = \{ ""Icon"", ""_spare"" \};", codec);
        Assert.Matches(@"K_\d+ = Array\.Empty<string>\(\);", codec);
        Assert.Contains("ScriptSerializer.LoadedAsset<global::Acacia.Engine.TextureAsset>(v)", codec, StringComparison.Ordinal);
    }

    [Fact]
    public void ScriptFieldAccessors_AHiddenNullableAssetCompilesWithoutWarnings()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public partial class Hero : AcaciaScript
                {
                    [SerializeField] private TextureAsset? _spare;
                }
            }
            """;
        CancellationToken cancellationToken = TestContext.Current.CancellationToken;
        CSharpCompilation compilation = CSharpCompilation.Create(
            "ScriptFieldAccessorNullability",
            new[] { CSharpSyntaxTree.ParseText(source, cancellationToken: cancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, nullableContextOptions: NullableContextOptions.Enable));

        CSharpGeneratorDriver.Create(new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() })
            .RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out _, cancellationToken);

        Assert.Empty(output.GetDiagnostics(cancellationToken).Where(diagnostic =>
            diagnostic.Severity >= DiagnosticSeverity.Warning &&
            diagnostic.Location.SourceTree?.FilePath.EndsWith("ScriptFieldAccessors.g.cs", StringComparison.Ordinal) == true));
    }

    /// <summary>
    /// The keys the reload tree of <paramref name="script"/> (fully qualified, with
    /// <c>global::</c>) stores, read from the tree codecs generated over
    /// <paramref name="behaviourOutput"/>.
    /// </summary>
    private static string[] ReloadTreeKeys(Compilation behaviourOutput, string script)
    {
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new[] { new TreeCodecGenerator().AsSourceGenerator() })
            .RunGeneratorsAndUpdateCompilation(behaviourOutput, out _, out _, TestContext.Current.CancellationToken);
        string codec = Assert.Single(Assert.Single(driver.GetRunResult().Results).GeneratedSources).SourceText.ToString();
        Match root = Regex.Match(codec, @"TreeSerializer\.Register<" + Regex.Escape(script) + @">\(W_(\d+),");
        Assert.True(root.Success, $"No tree codec root for {script}.");
        Match keys = Regex.Match(codec, @"\bK_" + root.Groups[1].Value + @" = (?:Array\.Empty<string>\(\)|\{(?<keys>[^}]*)\});");
        Assert.True(keys.Success, $"No key array for {script}.");
        return Regex.Matches(keys.Groups["keys"].Value, "\"([^\"]*)\"").Select(match => match.Groups[1].Value).ToArray();
    }
}
