using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class NoRustTwinTests
{
    private const string Marker = """
        namespace Acacia;
        [System.AttributeUsage(System.AttributeTargets.All)]
        internal sealed class NoRustTwinAttribute : System.Attribute
        {
            public NoRustTwinAttribute(string reason) { }
        }
        """;

    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunTwinAsync(string rustApi, string source) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Marked.cs", source),
                ("/repo/dotnet/Acacia/Analyzers/Markers/NoRustTwinAttribute.cs", Marker),
            ],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

    private static Task<ImmutableArray<Diagnostic>> RunReasonAsync(string source) =>
        AnalyzerTestHarness.RunAsync(
            new NoRustTwinReasonAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Marked.cs", source),
                ("/repo/dotnet/Acacia/Analyzers/Markers/NoRustTwinAttribute.cs", Marker),
            ]
        );

    [Fact]
    public async Task MarkedTypeIsNotReportedAsMissingATwin()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-ecs\tAcacia.Engine\tstruct\tCompass\t\t\tscript"),
            """
            namespace Acacia.Engine;
            [Acacia.NoRustTwin("Unity-style wrapper that C# alone needs")]
            public sealed class Lantern { public void Light() { } }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI008", only.Id);
        Assert.Contains("Compass", only.GetMessage());
    }

    [Fact]
    public async Task MarkedTypeDoesNotPairIntoAMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-audio-mixer\tAcacia.Engine\tstruct\tAudioEffectConfig\t\t\tscript"),
            """
            namespace Acacia.Engine;
            [Acacia.NoRustTwin("The editor lists presets only in C#")]
            public sealed class AudioEffectPreset { }
            """
        );

        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI010");
        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI007");
    }

    [Fact]
    public async Task MarkedMembersAreNotReportedAsMissingATwin()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv("acacia-ecs\tAcacia.Engine\tstruct\tTransform2D\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public struct Transform2D
            {
                [Acacia.NoRustTwin("Boxing helper for C# collections")]
                public object Box() => this;
                [Acacia.NoRustTwin("Convenience for C# string formatting")]
                public string Label { get; }
                [Acacia.NoRustTwin("Shared with a C# event bus")]
                public event System.Action? Changed;
                public int Unmarked() => 0;
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Contains("Transform2D.Unmarked", only.GetMessage());
    }

    [Fact]
    public async Task MarkedStaticClassMemberAndEnumMemberAreNotReported()
    {
        ImmutableArray<Diagnostic> diags = await RunTwinAsync(
            Tsv(
                "acacia-curve\tAcacia.Engine\tfn\t\tsample_linear\tmods=curve\tscript",
                "acacia-core\tAcacia.Engine\tenum\tMode\t\t\tscript",
                "acacia-core\tAcacia.Engine\tvariant\tMode\tFirst\tunit\tscript"
            ),
            """
            namespace Acacia.Engine;
            public static class Curve
            {
                public static float SampleLinear(float x) => x;
                [Acacia.NoRustTwin("C# lambdas have no Rust counterpart")]
                public static float Apply(System.Func<float, float> f) => f(0f);
            }
            public enum Mode
            {
                First,
                [Acacia.NoRustTwin("Kept for serialized C# data")]
                Legacy,
            }
            """
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task EmptyReasonIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunReasonAsync(
            """
            namespace Acacia.Engine;
            [Acacia.NoRustTwin("")]
            public sealed class Lantern { }
            [Acacia.NoRustTwin("   ")]
            public sealed class Torch { }
            """
        );

        Assert.Equal(2, diags.Count(d => d.Id == "ACAAPI011"));
        Assert.All(diags, d => Assert.Contains("[NoRustTwin]", d.GetMessage()));
    }

    [Fact]
    public async Task MissingReasonIsAnError()
    {
        ImmutableArray<Diagnostic> diags = await RunReasonAsync(
            """
            namespace Acacia.Engine;
            [Acacia.NoRustTwin]
            public sealed class Lantern { }
            """
        );

        Assert.Single(diags, d => d.Id == "ACAAPI011");
    }

    [Fact]
    public async Task UnrelatedAttributeWithSameNameCannotHideATwin()
    {
        const string source = """
            namespace Other;
            internal class NoRustTwinAttribute : System.Attribute { }
            [NoRustTwin] public class Lantern { }
            """;
        Assert.Empty(await RunReasonAsync(source));
        var missing = Assert.Single(await RunTwinAsync(Tsv(), source));
        Assert.Equal("ACAAPI007", missing.Id);
        Assert.Contains("Lantern", missing.GetMessage());
    }

    [Fact]
    public async Task ReasonGivenIsAccepted()
    {
        ImmutableArray<Diagnostic> diags = await RunReasonAsync(
            """
            namespace Acacia.Engine;
            [Acacia.NoRustTwin("C# only by design")]
            public sealed class Lantern { }
            """
        );

        Assert.Empty(diags);
    }
}
