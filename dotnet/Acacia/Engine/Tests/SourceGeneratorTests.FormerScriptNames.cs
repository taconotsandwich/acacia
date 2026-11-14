using System.Collections.Immutable;
using System.Text.Json;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A script class renamed with <c>[FormerlyNamed]</c>: the behaviour manifest lists its old
/// full names, so a scene that still stores one resolves to the renamed script.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void BehaviorManifest_ListsTheFormerNamesOfARenamedScript()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace Game
            {
                [FormerlyNamed("Game.Mover", "Old.Mover", "Game.Walker")]
                public partial class Walker : AcaciaScript { }

                public partial class Runner : AcaciaScript { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, outputCompilation);
        string behaviorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedBehaviorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(behaviorSource, "Json"));
        Dictionary<string, JsonElement> behaviors = document.RootElement
            .GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(item => item.GetProperty("fullName").GetString()!);
        Assert.Equal(
            ["Game.Mover", "Old.Mover"],
            behaviors["Game.Walker"].GetProperty("formerNames").EnumerateArray().Select(name => name.GetString()));
        Assert.False(behaviors["Game.Runner"].TryGetProperty("formerNames", out _));
    }
}
