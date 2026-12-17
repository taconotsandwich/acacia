using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class NoCSharpTwinTests
{
    private const string Marker = """
        namespace Acacia;
        [System.AttributeUsage(System.AttributeTargets.Assembly, AllowMultiple = true)]
        internal sealed class NoCSharpTwinAttribute : System.Attribute
        {
            public NoCSharpTwinAttribute(string rustPath, string reason) { }
        }
        """;

    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunTwinAsync(
        string rustApi,
        string source,
        string assemblyName = "Acacia.Engine"
    ) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Marked.cs", source),
                ("/repo/dotnet/Acacia/Analyzers/Markers/NoCSharpTwinAttribute.cs", Marker),
            ],
            assemblyName: assemblyName,
            rustPublicApiTsv: rustApi
        );

    private static Task<ImmutableArray<Diagnostic>> RunReasonAsync(string source) =>
        AnalyzerTestHarness.RunAsync(
            new NoRustTwinReasonAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Marked.cs", source),
                ("/repo/dotnet/Acacia/Analyzers/Markers/NoCSharpTwinAttribute.cs", Marker),
            ]
        );

    private static readonly string EveryItemKind = Tsv(
        "acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript",
        "acacia-ui-api\tAcacia.Engine\tstruct\tBeacon\t\t\tscript",
        "acacia-ui-api\tAcacia.Engine\tmethod\tBeacon\tflash\tself\tscript",
        "acacia-ui-api\tAcacia.Engine\tmethod\tBeacon\tdim\tself|trait\tscript",
        "acacia-ui-api\tAcacia.Engine\tfield\tBeacon\tcolor\t\tscript",
        "acacia-ui-api\tAcacia.Engine\tconst\tBeacon\tRANGE\t\tscript",
        "acacia-core\tAcacia.Engine\tenum\tMode\t\t\tscript",
        "acacia-core\tAcacia.Engine\tvariant\tMode\tFirst\tunit\tscript",
        "acacia-core\tAcacia.Engine\tvariant\tMode\tLegacy\tunit\tscript",
        "acacia-curve\tAcacia.Engine\tfn\t\tsample_noise\tmods=noise\tscript",
        "acacia-curve\tAcacia.Engine\tconst\t\tNOISE_SEED\tmods=noise\tscript",
        "acacia-ecs\tAcacia.Engine\tattribute\t\tinspect\t\tscript"
    );

    private const string EveryItemKindSource = """
        namespace Acacia.Engine;
        public struct Beacon { }
        public enum Mode { First }
        """;

    private const string EveryItemKindEntries = """
        [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "Rust owns the lamp")]
        [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::flash", "Rust-side signal")]
        [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::dim", "Rust trait method")]
        [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::color", "Rust field")]
        [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::RANGE", "Rust const")]
        [assembly: Acacia.NoCSharpTwin("acacia_core::Mode::Legacy", "Rust-only variant")]
        [assembly: Acacia.NoCSharpTwin("acacia_curve::sample_noise", "Rust free function")]
        [assembly: Acacia.NoCSharpTwin("acacia_curve::NOISE_SEED", "Rust free constant")]
        [assembly: Acacia.NoCSharpTwin("acacia_ecs::inspect", "Rust derive helper")]
        """;

    [Fact]
    public async Task EveryItemKindIsReportedWithoutEntries()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(EveryItemKind, EveryItemKindSource);

        Assert.Equal(9, diags.Count(d => d.Id == "ACAAPI008"));
    }

    [Fact]
    public async Task EntriesLeaveEveryItemKindOutOfTheCheck()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            EveryItemKind,
            EveryItemKindEntries + "\n" + EveryItemKindSource
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task DeclaredItemDoesNotPairIntoAMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-environment\tAcacia.Engine\tstruct\tContactShadow\t\t\tscript"),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_environment::ContactShadow", "Rust-only")]
            namespace Acacia.Engine;
            public struct ContactShadows { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI007", only.Id);
    }

    [Fact]
    public async Task OtherItemsOfTheSameTypeAreStillReported()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tBeacon\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tBeacon\tflash\tself\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tBeacon\tdim\tself\tscript"
            ),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::flash", "Rust-side signal")]
            namespace Acacia.Engine;
            public struct Beacon { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Beacon::dim", only.GetMessage());
    }

    [Fact]
    public async Task EmptyOrMissingReasonIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunReasonAsync(
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "")]
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon", "   ")]
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Torch")]
            """
        );

        Assert.Equal(3, diags.Count(d => d.Id == "ACAAPI011"));
        Assert.All(diags, d => Assert.Contains("[NoCSharpTwin]", d.GetMessage()));
        Assert.Contains(diags, d => d.GetMessage().Contains("'acacia_ui_api::Lantern'"));
    }

    [Fact]
    public async Task ReasonGivenAsAConstantExpressionIsAccepted()
    {
        ImmutableArray<Diagnostic> diags = await RunReasonAsync(
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", Acacia.Engine.Reasons.Lamp)]
            [assembly: Acacia.NoCSharpTwin(reason: "Named argument" + " reason", rustPath: "acacia_ui_api::Beacon")]
            namespace Acacia.Engine
            {
                public static class Reasons { public const string Lamp = "Rust owns the lamp"; }
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task PathNamingNoItemIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript"),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "Rust-only")]
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Torch", "Stale entry")]
            [assembly: Acacia.NoCSharpTwin("acacia-ui-api::Lantern", "Hyphenated crate name")]
            [assembly: Acacia.NoCSharpTwin("Lantern", "No crate")]
            """
        );

        Assert.Equal(3, diags.Count(d => d.Id == "ACAAPI012"));
        Assert.Contains(diags, d => d.GetMessage().Contains("'acacia_ui_api::Torch'"));
        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI008");
    }

    [Fact]
    public async Task PathNamingAnItemOfAnotherAssemblyIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript",
                "acacia-editor-ui\tAcacia.Editor\tstruct\tPanel\t\t\tscript"
            ),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "Rust-only")]
            [assembly: Acacia.NoCSharpTwin("acacia_editor_ui::Panel", "Belongs to the editor assembly")]
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI012", only.Id);
        Assert.Contains("'acacia_editor_ui::Panel'", only.GetMessage());
        Assert.Contains("'Acacia.Engine'", only.GetMessage());
    }

    [Fact]
    public async Task ItemThatHasATwinIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tBeacon\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tBeacon\tflash\tself\tscript"
            ),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon", "Has a twin")]
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Beacon::flash", "Has a twin")]
            namespace Acacia.Engine;
            public struct Beacon { public void Flash() { } }
            """
        );

        Assert.Equal(2, diags.Count(d => d.Id == "ACAAPI013"));
        Assert.Equal(2, diags.Length);
    }

    [Fact]
    public async Task MemberOfATypeWithoutATwinIsNotAContradiction()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv(
                "acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript",
                "acacia-ui-api\tAcacia.Engine\tmethod\tLantern\tlight\tself\tscript"
            ),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern::light", "Rust-only")]
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("'Lantern'", only.GetMessage());
    }

    [Fact]
    public async Task PathListedTwiceIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript"),
            """
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "Rust-only")]
            [assembly: Acacia.NoCSharpTwin("acacia_ui_api::Lantern", "Rust-only, again")]
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI014", only.Id);
        Assert.Contains("'acacia_ui_api::Lantern'", only.GetMessage());
    }

    [Fact]
    public async Task UnrelatedAttributeWithSameNameCannotHideATwin()
    {
        const string source = """
            [assembly: Other.NoCSharpTwin("acacia_ui_api::Lantern", "Not the marker")]
            namespace Other
            {
                [System.AttributeUsage(System.AttributeTargets.Assembly, AllowMultiple = true)]
                internal class NoCSharpTwinAttribute : System.Attribute
                {
                    public NoCSharpTwinAttribute(string rustPath, string reason) { }
                }
            }
            """;

        Assert.Empty(await RunReasonAsync(source));
        Diagnostic missing = Assert.Single(
            await RunTwinAsync(Tsv("acacia-ui-api\tAcacia.Engine\tstruct\tLantern\t\t\tscript"), source)
        );
        Assert.Equal("ACAAPI008", missing.Id);
        Assert.Contains("Lantern", missing.GetMessage());
    }
}
