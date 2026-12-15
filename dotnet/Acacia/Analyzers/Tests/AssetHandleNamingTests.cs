using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class AssetHandleNamingTests
{
    private const string AssetBase = """
        namespace Acacia.Engine;
        public abstract class Asset { }
        """;

    [Fact]
    public async Task PassesGoodAssetHandleNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class TerrainDataAsset : Asset { }
            public sealed class Tileset3DAsset : Asset { }
            public sealed class Sprite2DAsset : Asset { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AssetHandleNamingAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Asset.cs", AssetBase),
                ("/repo/dotnet/Acacia/Engine/GoodAssets.cs", source),
            ]);

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsBadAssetHandleNames()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class Sprite : Asset { }
            public sealed class TilesetAsset3D : Asset { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new AssetHandleNamingAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Asset.cs", AssetBase),
                ("/repo/dotnet/Acacia/Engine/BadAssets.cs", source),
            ]);

        Assert.Equal(2, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI001", d.Id));
        Assert.Contains(
            diags,
            d => d.GetMessage().Contains("Sprite") && d.GetMessage().Contains("must end in 'Asset'"));
        Assert.Contains(
            diags,
            d => d.GetMessage().Contains("TilesetAsset3D")
                && d.GetMessage().Contains("places dimension suffix '3D' after 'Asset'"));
    }
}
