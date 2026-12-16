using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class TwinCheckTests
{
    [Fact]
    public async Task PassesAllApprovedMappingRules()
    {
        string rustApi = string.Join(
            "\n",
            "# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript",
            "acacia-core\tAcacia.Engine\tstruct\tAsset\t\t\tscript",
            "acacia-terrain\tAcacia.Engine\tstruct\tTerrainData\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tstruct\tRay\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tfield\tRay\torigin\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tfield\tRay\tdirection\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tstruct\tPhysics2D\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tnew\tassoc\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tgravity\tself\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tset_gravity\tself\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\traycast\tself\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\traycast_all\tself\tscript",
            "acacia-audio\tAcacia.Engine\tdata_enum\tAudioPlacement\t\t\tscript",
            "acacia-audio\tAcacia.Engine\tvariant\tAudioPlacement\tAt2D\tdata\tscript",
            "acacia-audio\tAcacia.Engine\tvariant\tAudioPlacement\tAt3D\tdata\tscript",
            "acacia-audio\tAcacia.Engine\tvariant_field\tAudioPlacement::At2D\tposition\t\tscript",
            "acacia-vfx\tAcacia.Engine\tdata_enum\tTagPayload\t\t\tscript",
            "acacia-vfx\tAcacia.Engine\tvariant\tTagPayload\tFloat\tdata\tscript",
            "acacia-vfx\tAcacia.Engine\tvariant\tTagPayload\tInt\tdata\tscript"
        );

        string source = """
            using System;
            using System.Collections;
            namespace Acacia.Engine;

            public abstract class Asset { }
            public sealed class TerrainDataAsset : Asset { }
            public readonly struct FfiInternal { public int X; }
            public static class NativeMethods { public static void Raw() { } }

            public struct Ray
            {
                public float Origin;
                public float Direction;
            }

            public sealed class Physics2D : IDisposable, IEnumerable
            {
                public Physics2D() { }
                public Physics2D(int unused) : this() { }
                public float Gravity { get; set; }
                public bool Raycast(float origin, float direction, float maxDist) => true;
                public bool Raycast(float origin, float direction) => Raycast(origin, direction, 100f);
                public bool Raycast(Ray ray) => Raycast(ray.Origin, ray.Direction, 100f);
                public int Raycast(float origin, float direction, int[] hits) => 0;
                public override string ToString() => "Physics2D";
                public override bool Equals(object? obj) => ReferenceEquals(this, obj);
                public override int GetHashCode() => 0;
                public void Dispose() { }
                public IEnumerator GetEnumerator() => Array.Empty<int>().GetEnumerator();
                public static bool operator ==(Physics2D? a, Physics2D? b) => ReferenceEquals(a, b);
                public static bool operator !=(Physics2D? a, Physics2D? b) => !ReferenceEquals(a, b);
            }

            public enum AudioPlacementKind { At2D, At3D }
            public readonly struct AudioPlacement
            {
                public AudioPlacementKind Kind => AudioPlacementKind.At2D;
                public float Position => 0f;
                public static AudioPlacement At2D(float position) => default;
                public static AudioPlacement At3D(float position) => default;
            }

            public abstract record TagPayload
            {
                public sealed record Float(float Value) : TagPayload;
                public sealed record Int(int Value) : TagPayload;
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TwinGood.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsMissingTwinsInBothDirections()
    {
        string rustApi = string.Join(
            "\n",
            "# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript",
            "acacia-ecs\tAcacia.Engine\tstruct\tTransform2D\t\t\tscript",
            "acacia-ecs\tAcacia.Engine\tfield\tTransform2D\tposition\t\tscript",
            "acacia-ecs\tAcacia.Engine\tmethod\tTransform2D\tbounce\tself\tscript",
            "acacia-ecs\tAcacia.Engine\tstruct\tCompass\t\t\tscript"
        );

        string source = """
            namespace Acacia.Engine;

            public struct Transform2D
            {
                public float Position;
                public void Spin() { }
            }

            public sealed class Lantern { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TwinBad.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Lantern"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Transform2D.Spin"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Compass"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Transform2D::bounce"));
        Assert.Equal(4, diags.Length);
    }

    [Fact]
    public async Task ScriptModuleBoundaryControlsBothDirections()
    {
        string rustApi = string.Join(
            "\n",
            "# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail\tscript",
            "acacia-physics2d\tAcacia.Engine\tstruct\tExportedMissing\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tstruct\tUnexportedInternal\t\t\t",
            "acacia-physics2d\tAcacia.Engine\tstruct\tExportedMatched\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tExportedMatched\tmissing_member\tself\tscript",
            "acacia-physics2d\tAcacia.Engine\tstruct\tUnexportedRustTwin\t\t\t"
        );

        string source = """
            namespace Acacia.Engine;

            public struct ExportedMatched { }
            public struct UnexportedRustTwin { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/ScriptBoundary.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        // 1. Exported through `script` and missing a C# twin -> flagged (ACAAPI008).
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("ExportedMissing"));
        // 2. Same item without `script` export -> NOT flagged.
        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("UnexportedInternal"));
        // 3. Member of an exported type -> checked (ACAAPI008).
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("ExportedMatched::missing_member"));
        // 4. C# name whose Rust twin is NOT exported via `script` -> flagged (ACAAPI007).
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("UnexportedRustTwin"));
        Assert.Equal(3, diags.Length);
    }

    [Fact]
    public async Task InterfacePrefixMatchesRustTraitOnly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-script-rs\tAcacia.Engine\tmethod\tUpdate\tupdate\ttrait\tscript",
            "acacia-script-rs\tAcacia.Engine\ttrait\tUpdate\t\t\tscript",
            "acacia-core\tAcacia.Engine\tstruct\tNotATrait\t\t\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public interface IUpdate { void Update(); }
            public interface INotATrait { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TraitMap.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("IUpdate") || d.GetMessage().Contains("'Update'"));
        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI007" || d.Id == "ACAAPI008");
        Assert.Contains(diags, d =>
            d.Id == "ACAAPI010" && d.GetMessage().Contains("INotATrait") && d.GetMessage().Contains("'NotATrait'")
        );
    }

    [Fact]
    public async Task TryOutBoolMatchesFallibleRustMethodOnly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-curve\tAcacia.Engine\tstruct\tEase\t\t\tscript",
            "acacia-curve\tAcacia.Engine\tmethod\tEase\tfrom_name\tassoc|fallible\tscript",
            "acacia-curve\tAcacia.Engine\tmethod\tEase\tevaluate\tself\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public struct Ease
            {
                public static bool TryFromName(string name, out Ease ease) { ease = default; return true; }
                public bool TryEvaluate(float t, out float v) { v = t; return true; }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TryOut.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("TryFromName"));
        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("from_name"));
        Assert.Contains(diags, d =>
            d.Id == "ACAAPI010"
            && d.GetMessage().Contains("Ease.TryEvaluate")
            && d.GetMessage().Contains("Ease::evaluate")
        );
    }

    [Fact]
    public async Task StructFieldOrderConstructorMatchesStructLiteralWithoutNew()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics3d\tAcacia.Engine\tstruct\tContactPoint3D\t\tpub_fields=point,normal,depth\tscript",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tpoint\t\tscript",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tnormal\t\tscript",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tdepth\t\tscript",
            "acacia-physics3d\tAcacia.Engine\tstruct\tSwappedPoint\t\tpub_fields=point,normal\tscript",
            "acacia-physics3d\tAcacia.Engine\tfield\tSwappedPoint\tpoint\t\tscript",
            "acacia-physics3d\tAcacia.Engine\tfield\tSwappedPoint\tnormal\t\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public readonly struct ContactPoint3D
            {
                public float Point { get; }
                public float Normal { get; }
                public float Depth { get; }
                public ContactPoint3D(float point, float normal, float depth)
                {
                    Point = point; Normal = normal; Depth = depth;
                }
            }
            public readonly struct SwappedPoint
            {
                public float Point { get; }
                public float Normal { get; }
                public SwappedPoint(float normal, float point) { Point = point; Normal = normal; }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/StructLiteral.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("ContactPoint3D"));
        Assert.Single(diags);
        Assert.Equal("ACAAPI007", diags[0].Id);
        Assert.Contains("SwappedPoint.ctor", diags[0].GetMessage());
    }

    [Fact]
    public async Task ExceptionMatchesSameSubjectErrorOnly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-tree\tAcacia.Engine\tstruct\tTreeError\t\t\tscript",
            "acacia-net\tAcacia.Engine\tstruct\tNetError\t\t\tscript"
        );

        string source = """
            using System;
            namespace Acacia.Engine;
            public sealed class NetException : Exception { }
            public sealed class TreeValueException : Exception { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/ExceptionMap.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d =>
            d.GetMessage().Contains("NetException") || d.GetMessage().Contains("NetError")
        );
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("TreeValueException"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("TreeError"));
    }

    [Fact]
    public async Task ModuleFreeFnAndConstMatchNamedStaticClassStrictly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics2d\tAcacia.Engine\tfn\t\traycast\tmods=physics2d|fallible\tscript",
            "acacia-physics2d\tAcacia.Engine\tconst\t\tMAX_HITS\tmods=physics2d\tscript",
            "acacia-curve\tAcacia.Engine\tfn\t\tsample_linear\tmods=curve\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public static class Physics2D
            {
                public const int MaxHits = 16;
                public static bool TryRaycast(float x, out int hit) { hit = 0; return true; }
            }
            public static class WrongClass
            {
                public static float SampleLinear(float x) => x;
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/ModuleStatic.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d =>
            d.GetMessage().Contains("Physics2D")
            || d.GetMessage().Contains("raycast")
            || d.GetMessage().Contains("MAX_HITS")
        );
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("WrongClass"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("sample_linear"));
    }

    [Fact]
    public async Task AttributeMatchesRustDeriveAndProcMacroAttributes()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-script-rs-derive\tAcacia.Engine\tattribute\t\tscript\tproc_macro_attribute\tscript",
            "acacia-derive\tAcacia.Engine\tattribute\t\tcomponent\tderive_helper\tscript",
            "acacia-derive\tAcacia.Engine\tattribute\t\torphan_attr\tderive_helper\tscript"
        );

        string source = """
            using System;
            namespace Acacia.Engine;
            public sealed class ScriptAttribute : Attribute { }
            public sealed class ComponentAttribute : Attribute { }
            public sealed class MissingRustAttribute : Attribute { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/AttributeMap.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.DoesNotContain(diags, d =>
            d.GetMessage().Contains("ScriptAttribute") || d.GetMessage().Contains("ComponentAttribute")
        );
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("MissingRustAttribute"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("orphan_attr"));
    }

    [Fact]
    public async Task UnapprovedParticlesTypedGetSetStillFlagsAsApiBug()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-vfx\tAcacia.Engine\tstruct\tParticleParameters\t\t\tscript",
            "acacia-vfx\tAcacia.Engine\tmethod\tParticleParameters\tget\tself|fallible\tscript",
            "acacia-vfx\tAcacia.Engine\tmethod\tParticleParameters\tset\tself\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public sealed class ParticleParameters
            {
                public float GetFloat(string name) => 0f;
                public void SetFloat(string name, float v) { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/ParticlesCheck.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.Equal(2, diags.Count(d => d.Id == "ACAAPI010"));
        Assert.Contains(diags, d =>
            d.GetMessage().Contains("ParticleParameters.GetFloat") && d.GetMessage().Contains("ParticleParameters::get")
        );
        Assert.Contains(diags, d =>
            d.GetMessage().Contains("ParticleParameters.SetFloat") && d.GetMessage().Contains("ParticleParameters::set")
        );
        Assert.DoesNotContain(diags, d => d.Id == "ACAAPI007" || d.Id == "ACAAPI008");
    }

    [Fact]
    public async Task TwinSeedModeEmitsMatchedItemsAndTwins()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics2d\tAcacia.Engine\tstruct\tContactPoint2D\t\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tfn\t\traycast\tmods=physics2d|fallible\tscript",
            "acacia-physics2d\tAcacia.Engine\tconst\t\tMAX_HITS\tmods=physics2d\tscript",
            "acacia-script-rs-derive\tAcacia.Engine\tattribute\t\tscript\tproc_macro_attribute\tscript"
        );

        string source = """
            using System;
            namespace Acacia.Engine;
            public struct ContactPoint2D { }
            public sealed class ScriptAttribute : Attribute { }
            public static class Physics2D
            {
                public const int MaxHits = 16;
                public static bool TryRaycast(float x, out int hit) { hit = 0; return true; }
            }
            """;

        var opts = new Dictionary<string, string> { ["build_property.AcaciaEmitTwinSeed"] = "true" };
        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/SeedSample.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi,
            globalOptions: opts
        );

        string[] seedLines = diags
            .Where(d => d.Id == "ACAAPI009")
            .Select(d => d.GetMessage())
            .OrderBy(s => s, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(
            new[]
            {
                "acacia-physics2d\tAcacia.Engine\tconst\tMAX_HITS\tPhysics2D.MaxHits",
                "acacia-physics2d\tAcacia.Engine\tfn\traycast\tPhysics2D.TryRaycast",
                "acacia-physics2d\tAcacia.Engine\tstruct\tContactPoint2D\tContactPoint2D",
                "acacia-script-rs-derive\tAcacia.Engine\tattribute\tscript\tScriptAttribute",
            },
            seedLines
        );
    }

    [Fact]
    public async Task TypeAliasMatchesCSharpTwinLikeAliasedType()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics2d\tAcacia.Engine\tfield\tJoint2D\tbody_a\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tfield\tJoint2D\tbody_b\t\tscript",
            "acacia-physics2d\tAcacia.Engine\tmethod\tJoint2D\tis_broken\tself\tscript",
            "acacia-physics2d\tAcacia.Engine\ttype_alias\tJoint2D\t\t"
                + "alias_of=acacia-physics-core::Joint|alias_kind=struct|pub_fields=body_a,body_b\tscript",
            "acacia-navigation2d\tAcacia.Engine\ttype_alias\tUnmatchedAlias2D\t\t"
                + "alias_of=acacia-navigation::NavPath|alias_kind=struct\tscript"
        );

        string source = """
            namespace Acacia.Engine;
            public readonly struct Joint2D
            {
                public uint BodyA { get; }
                public uint BodyB { get; }
                public Joint2D(uint bodyA, uint bodyB) { BodyA = bodyA; BodyB = bodyB; }
                public bool IsBroken() => false;
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/JointAlias.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi
        );

        Assert.Single(diags);
        Assert.Equal("ACAAPI008", diags[0].Id);
        Assert.Contains("type_alias 'UnmatchedAlias2D'", diags[0].GetMessage());
    }
}
