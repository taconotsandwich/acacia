using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class TwinMismatchTests
{
    private static string Tsv(params string[] rows) =>
        string.Join("\n", ["# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript", .. rows]);

    private static Task<ImmutableArray<Diagnostic>> RunAsync(
        string rustApi,
        string source,
        IEnumerable<string>? preprocessorSymbols = null
    ) =>
        AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/Mismatch.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi,
            preprocessorSymbols: preprocessorSymbols
        );

    [Fact]
    public async Task PluralAgainstSingularTypeIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-environment\tAcacia.Engine\tstruct\tContactShadow\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public struct ContactShadows { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("'ContactShadows'", only.GetMessage());
        Assert.Contains("'ContactShadow'", only.GetMessage());
        Assert.Contains("acacia-environment", only.GetMessage());
    }

    [Fact]
    public async Task ExtraWordInOneNameIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-render\tAcacia.Engine\tstruct\tSkyboxRenderFeature\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public sealed class SkyboxFeature { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
    }

    [Fact]
    public async Task OneDifferingWordIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-audio-mixer\tAcacia.Engine\tstruct\tAudioEffectConfig\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public sealed class AudioEffectPreset { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("AudioEffectPreset", only.GetMessage());
        Assert.Contains("AudioEffectConfig", only.GetMessage());
    }

    [Fact]
    public async Task UnrelatedNamesStayTwoMissingTwinWarnings()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-ecs\tAcacia.Engine\tstruct\tCompass\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public sealed class Lantern { }
            """
        );

        Assert.Equal(2, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Lantern"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Compass"));
    }

    [Fact]
    public async Task DifferentDimensionsDoNotPair()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-zone\tAcacia.Engine\tstruct\tZone2D\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public sealed class Zone3D { }
            """
        );

        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI010");
        Assert.Equal(2, diags.Length);
    }

    [Fact]
    public async Task MemberNamedDifferentlyInAMatchedTypeIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-tween\tAcacia.Engine\tstruct\tTimer\t\t\tscript",
                "acacia-tween\tAcacia.Engine\tmethod\tTimer\tduration_seconds\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class Timer { public float Duration() => 0f; }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("Timer.Duration", only.GetMessage());
        Assert.Contains("Timer::duration_seconds", only.GetMessage());
    }

    [Fact]
    public async Task MembersNamedAlikeAcrossStaticAndInstanceStayFourWarnings()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-editor-rs\tAcacia.Engine\tstruct\tSlot\t\t\tscript",
                "acacia-editor-rs\tAcacia.Engine\tmethod\tSlot\tvalue\tassoc\tscript",
                "acacia-editor-rs\tAcacia.Engine\tmethod\tSlot\tcount\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public readonly struct Slot
            {
                public int NodeValue => 0;
                public static int ItemCount() => 0;
            }
            """
        );

        Assert.Equal(4, diags.Length);
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Slot.NodeValue'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Slot::value'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'Slot.ItemCount'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("'Slot::count'"));
    }

    [Fact]
    public async Task StaticClassMemberNamedDifferentlyFromASelfMethodIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-time\tAcacia.Engine\tstruct\tClock\t\t\tscript",
                "acacia-time\tAcacia.Engine\tmethod\tClock\tpause_all\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public static class Clock
            {
                public static void Pause() { }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("Clock.Pause", only.GetMessage());
        Assert.Contains("Clock::pause_all", only.GetMessage());
    }

    [Fact]
    public async Task TryFindPathAgainstInfallibleFindPathStaysAMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-navigation3d\tAcacia.Engine\tstruct\tTiledNavMeshQuery\t\t\tscript",
                "acacia-navigation3d\tAcacia.Engine\tmethod\tTiledNavMeshQuery\tfind_path\tself\tscript"
            ),
            """
            namespace Acacia.Engine;
            public sealed class TiledNavMeshQuery
            {
                public bool TryFindPath(float from, float to, out float[] path) { path = new float[0]; return true; }
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
    }

    [Fact]
    public async Task PlainMethodDoesNotHideTryMismatch()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-navigation3d\tAcacia.Engine\tstruct\tTiledNavMeshQuery\t\t\tscript",
                "acacia-navigation3d\tAcacia.Engine\tmethod\tTiledNavMeshQuery\tfind_path\tself\tscript"
            ),
            """
            public class TiledNavMeshQuery
            {
                public int FindPath() => 0;
                public bool TryFindPath(out int path) { path = 0; return false; }
            }
            """
        );
        var mismatch = Assert.Single(diags);
        Assert.Equal("ACAAPI010", mismatch.Id);
        Assert.Contains("TryFindPath", mismatch.GetMessage());
    }

    [Fact]
    public async Task SharedWordsAndAmbiguousMatchesStayWarnings()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-ecs\tAcacia.Engine\tstruct\tWorld\t\t\tscript",
                "acacia-ecs\tAcacia.Engine\tmethod\tWorld\tset_tags\tself\tscript",
                "acacia-ecs\tAcacia.Engine\tmethod\tWorld\tclock\tself\tscript"
            ),
            """
            public class World
            {
                public void FindTags() { }
                public int GameClock => 0;
                public int RealClock => 0;
            }
            """
        );
        Assert.Equal(5, diags.Length);
        Assert.All(diags, d => Assert.Equal(DiagnosticSeverity.Warning, d.Severity));
    }

    [Fact]
    public async Task DifferentSubjectsWithSameVerbAndSuffixStayWarnings()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-audio\tAcacia.Engine\tstruct\tMixer\t\t\tscript",
                "acacia-audio\tAcacia.Engine\tmethod\tMixer\tset_bus_paused\tself\tscript"
            ),
            "public class Mixer { public void SetCapturePaused() { } }"
        );
        Assert.Equal(2, diags.Length);
        Assert.All(diags, d => Assert.Equal(DiagnosticSeverity.Warning, d.Severity));
    }

    [Fact]
    public async Task CommandsAndDataWithTheSameNounAreDifferentItems()
    {
        var diags = await RunAsync(
            Tsv(
                "acacia-net\tAcacia.Engine\tstruct\tServer\t\t\tscript",
                "acacia-net\tAcacia.Engine\tmethod\tServer\tclear_routes\tself\tscript",
                "acacia-net\tAcacia.Engine\tfield\tServer\tclient_list\t\tscript"
            ),
            "public class Server { public int Routes => 0; public void Client() { } }"
        );
        Assert.Equal(4, diags.Length);
        Assert.All(diags, d => Assert.Equal(DiagnosticSeverity.Warning, d.Severity));
    }

    [Fact]
    public async Task StaticModuleMemberNamedDifferentlyIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-curve\tAcacia.Engine\tfn\t\tsample_linear\tmods=curve\tscript"),
            """
            namespace Acacia.Engine;
            public static class Curve
            {
                public static float SampleLinearly(float x) => x;
            }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("Curve.SampleLinearly", only.GetMessage());
    }

    [Fact]
    public async Task EnumMemberNamedDifferentlyIsOneMismatch()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv(
                "acacia-audio\tAcacia.Engine\tenum\tFalloff\t\t\tscript",
                "acacia-audio\tAcacia.Engine\tvariant\tFalloff\tLinear\tunit\tscript",
                "acacia-audio\tAcacia.Engine\tvariant\tFalloff\tInverseSquare\tunit\tscript"
            ),
            """
            namespace Acacia.Engine;
            public enum Falloff { Linear, InverseSquareLaw }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("Falloff.InverseSquareLaw", only.GetMessage());
    }

    [Fact]
    public async Task RustErrorTypeDoesNotPairWithNonErrorCSharpType()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-input\tAcacia.Engine\tenum\tInputUserError\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public sealed class InputUserBindings { }
            """
        );

        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI010");
        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI007", only.Id);
        Assert.Contains("InputUserBindings", only.GetMessage());
    }

    [Fact]
    public async Task RustErrorTypeStillPairsWithNearMissCSharpErrorType()
    {
        ImmutableArray<Diagnostic> diags = await RunAsync(
            Tsv("acacia-editor-rs\tAcacia.Engine\tdata_enum\tGraphEditorError\t\t\tscript"),
            """
            namespace Acacia.Engine;
            public enum GraphEditorsError { }
            """
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI010", only.Id);
        Assert.Contains("GraphEditorsError", only.GetMessage());
        Assert.Contains("GraphEditorError", only.GetMessage());
    }

    [Fact]
    public async Task PackageFilteredCompilationSkipsDisabledRustTwinsAndAvoidsFalseMismatch()
    {
        string rustApi = Tsv(
            "acacia-audio\tAcacia.Engine\tstruct\tAudioSpawnOptions\t\t\tscript",
            "acacia-render\tAcacia.Engine\tstruct\tRenderTextureHandle\t\t\tscript",
            "acacia-ui\tAcacia.Engine\tstruct\tUIImage\t\t\tscript",
            "acacia-ui\tAcacia.Engine\tmethod\tUIImage\ttexture\tself\tscript",
            "acacia-ui\tAcacia.Engine\tmethod\tUIImage\tsprite\tself\tscript"
        );
        const string source = """
            namespace Acacia.Engine;
            public readonly record struct SpawnOptions { }
            public readonly record struct RenderTextureDescriptor { }
            public readonly struct UIImage
            {
                public int Texture => 0;
            #if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
                public int Sprite => 0;
            #endif
            }
            """;

        ImmutableArray<Diagnostic> unfiltered = await RunAsync(rustApi, source);
        Assert.Contains(unfiltered, d =>
            d.Id == "ACAAPI010"
            && d.GetMessage().Contains("'SpawnOptions'")
            && d.GetMessage().Contains("'AudioSpawnOptions'")
        );
        Assert.Contains(unfiltered, d =>
            d.Id == "ACAAPI010"
            && d.GetMessage().Contains("'RenderTextureDescriptor'")
            && d.GetMessage().Contains("'RenderTextureHandle'")
        );

        ImmutableArray<Diagnostic> filtered = await RunAsync(
            rustApi,
            source,
            preprocessorSymbols: ["ACACIA_ENGINE_PACKAGE_FILTERED", "ACACIA_ENGINE_PACKAGE_ACACIA_CORE"]
        );
        Assert.DoesNotContain(filtered, d => d.Id == "ACAAPI010");
        Assert.DoesNotContain(filtered, d => d.Id == "ACAAPI008");
        Assert.Equal(2, filtered.Length);
        Assert.Contains(filtered, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'SpawnOptions'"));
        Assert.Contains(filtered, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("'RenderTextureDescriptor'"));
    }

    [Fact]
    public void MissingTwinsAreWarningsAndNameProblemsAreErrors()
    {
        Assert.Equal(DiagnosticSeverity.Warning, DiagnosticDescriptors.MissingRustTwin.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Warning, DiagnosticDescriptors.MissingCSharpTwin.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Error, DiagnosticDescriptors.NameMismatch.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Error, DiagnosticDescriptors.NonPublicNestedTypesOnly.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Error, DiagnosticDescriptors.NamespaceEqualsFolder.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Error, DiagnosticDescriptors.OneTopLevelTypePerFile.DefaultSeverity);
        Assert.Equal(DiagnosticSeverity.Error, DiagnosticDescriptors.TwinMarkerNeedsReason.DefaultSeverity);
    }
}
