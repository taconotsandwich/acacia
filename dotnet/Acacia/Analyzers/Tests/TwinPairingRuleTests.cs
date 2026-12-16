using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class TwinPairingRuleTests
{
    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunAsync(string rustApi, string source) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Pairing.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

    [Fact]
    public async Task MutAccessorPairsWithItsPlainAccessor()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tSlot\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tSlot\tvalue\tself\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tSlot\tvalue_mut\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Slot { public float Value { get; set; } }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task WithBuilderPairsWithItsField()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-ui-style\tAcacia.Engine\tstruct\tStyle\t\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tfield\tStyle\tcolor\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tmethod\tStyle\twith_color\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Style { public float Color { get; init; } }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task WithPrefixDoesNotEraseAnOperationName()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-ui-style\tAcacia.Engine\tstruct\tStyle\t\t\tscript",
                "acacia-ui-style\tAcacia.Engine\tmethod\tStyle\twith_color\tself\tscript"
            ),
            "public class Style { public void Color() { } }"
        );
        Assert.Equal("ACAAPI010", Assert.Single(diags).Id);
    }

    [Fact]
    public async Task EnumAllConstantNeedsNoCSharpTwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-core\tAcacia.Engine\tenum\tMode\t\t\tscript",
                "acacia-core\tAcacia.Engine\tvariant\tMode\tFirst\tunit\tscript",
                "acacia-core\tAcacia.Engine\tvariant\tMode\tSecond\tunit\tscript",
                "acacia-core\tAcacia.Engine\tconst\tMode\tALL\t\tscript"
            ),
            """
            namespace Acacia.Engine;
            public enum Mode { First, Second }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task AllConstantOfAStructStillNeedsATwin()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-core\tAcacia.Engine\tstruct\tPalette\t\t\tscript",
                "acacia-core\tAcacia.Engine\tconst\tPalette\tALL\t\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Palette { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Palette::ALL", only.GetMessage());
    }

    [Fact]
    public async Task IsPrefixedCSharpMemberPairsWithBareRustName()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tempty\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public bool IsEmpty => true; }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task CountPairsWithLen()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tlen\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public int Count => 0; }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task LengthDoesNotPairWithLen()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-collections\tAcacia.Engine\tstruct\tBag\t\t\tscript",
                "acacia-collections\tAcacia.Engine\tmethod\tBag\tlen\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Bag { public int Length => 0; }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Bag.Length"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Bag::len"));
    }

    [Fact]
    public async Task NetSerializableHelperPairsWithINetSerializable()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-net-derive\tAcacia.Engine\tattribute\t\tnet_serializable\tderive_helper\tscript"),
            """
            namespace Acacia.Engine;
            public interface INetSerializable { }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task OtherInterfacesDoNotPairWithTheHelper()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-net-derive\tAcacia.Engine\tattribute\t\tnet_serializable\tderive_helper\tscript"),
            """
            namespace Acacia.Engine;
            public interface INetMessage { }
            """
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("net_serializable"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("INetMessage"));
    }
}
