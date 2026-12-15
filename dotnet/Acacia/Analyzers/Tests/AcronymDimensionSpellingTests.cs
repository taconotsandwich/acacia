using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class AcronymDimensionSpellingTests
{
    [Fact]
    public async Task PassesValidUiAndDimensionNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class UICanvas
            {
                public uint UIntValue { get; set; }
                public string GuidText { get; set; } = "";
                public void Query2D() { }
                public void Transform3D() { }
                public void BuildFluidSuite() { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/UICanvas.cs", source)]);

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsBadUiAndDimensionNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class UiCanvas
            {
                public int GetUi() => 0;
                public int Transform_2D() => 0;
                public int Physics_3d() => 0;
                public int Vector2d() => 0;
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AcronymDimensionSpellingAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/UiCanvas.cs", source)]);

        Assert.Equal(5, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI002", d.Id));
    }
}
