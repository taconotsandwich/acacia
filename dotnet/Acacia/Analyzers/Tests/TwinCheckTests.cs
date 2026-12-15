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
            "# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail",
            "acacia-core\tAcacia.Engine\tstruct\tAsset\t\t",
            "acacia-terrain\tAcacia.Engine\tstruct\tTerrainData\t\t",
            "acacia-physics2d\tAcacia.Engine\tstruct\tRay\t\t",
            "acacia-physics2d\tAcacia.Engine\tfield\tRay\torigin\t",
            "acacia-physics2d\tAcacia.Engine\tfield\tRay\tdirection\t",
            "acacia-physics2d\tAcacia.Engine\tstruct\tPhysics2D\t\t",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tnew\tassoc",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tgravity\tself",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\tset_gravity\tself",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\traycast\tself",
            "acacia-physics2d\tAcacia.Engine\tmethod\tPhysics2D\traycast_all\tself",
            "acacia-audio\tAcacia.Engine\tdata_enum\tAudioPlacement\t\t",
            "acacia-audio\tAcacia.Engine\tvariant\tAudioPlacement\tAt2D\tdata",
            "acacia-audio\tAcacia.Engine\tvariant\tAudioPlacement\tAt3D\tdata",
            "acacia-audio\tAcacia.Engine\tvariant_field\tAudioPlacement::At2D\tposition\t",
            "acacia-vfx\tAcacia.Engine\tdata_enum\tTagPayload\t\t",
            "acacia-vfx\tAcacia.Engine\tvariant\tTagPayload\tFloat\tdata",
            "acacia-vfx\tAcacia.Engine\tvariant\tTagPayload\tInt\tdata");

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
            rustPublicApiTsv: rustApi);

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsMissingTwinsInBothDirections()
    {
        string rustApi = string.Join(
            "\n",
            "# Columns: crate\ttarget\tkind\ttype_name\tmember_name\tdetail",
            "acacia-ecs\tAcacia.Engine\tstruct\tTransform2D\t\t",
            "acacia-ecs\tAcacia.Engine\tfield\tTransform2D\tposition\t",
            "acacia-ecs\tAcacia.Engine\tmethod\tTransform2D\trust_only_method\tself",
            "acacia-ecs\tAcacia.Engine\tstruct\tRustOnlyType\t\t");

        string source = """
            namespace Acacia.Engine;

            public struct Transform2D
            {
                public float Position;
                public void CSharpOnlyMethod() { }
            }

            public sealed class CSharpOnlyType { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TwinBad.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi);

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("CSharpOnlyType"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Transform2D.CSharpOnlyMethod"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("RustOnlyType"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Transform2D::rust_only_method"));
        Assert.Equal(4, diags.Length);
    }

    [Fact]
    public async Task InterfacePrefixMatchesRustTraitOnly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-script-rs\tAcacia.Engine\tmethod\tUpdate\tupdate\ttrait",
            "acacia-script-rs\tAcacia.Engine\ttrait\tUpdate\t\t",
            "acacia-core\tAcacia.Engine\tstruct\tNotATrait\t\t");

        string source = """
            namespace Acacia.Engine;
            public interface IUpdate { void Update(); }
            public interface INotATrait { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new TwinCheckAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/TraitMap.cs", source)],
            assemblyName: "Acacia.Engine",
            rustPublicApiTsv: rustApi);

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("IUpdate") || d.GetMessage().Contains("'Update'"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("INotATrait"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("NotATrait"));
    }

    [Fact]
    public async Task TryOutBoolMatchesFallibleRustMethodOnly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-curve\tAcacia.Engine\tstruct\tEase\t\t",
            "acacia-curve\tAcacia.Engine\tmethod\tEase\tfrom_name\tassoc|fallible",
            "acacia-curve\tAcacia.Engine\tmethod\tEase\tevaluate\tself");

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
            rustPublicApiTsv: rustApi);

        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("TryFromName"));
        Assert.DoesNotContain(diags, d => d.GetMessage().Contains("from_name"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("Ease.TryEvaluate"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("Ease::evaluate"));
    }

    [Fact]
    public async Task StructFieldOrderConstructorMatchesStructLiteralWithoutNew()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics3d\tAcacia.Engine\tstruct\tContactPoint3D\t\tpub_fields=point,normal,depth",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tpoint\t",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tnormal\t",
            "acacia-physics3d\tAcacia.Engine\tfield\tContactPoint3D\tdepth\t",
            "acacia-physics3d\tAcacia.Engine\tstruct\tSwappedPoint\t\tpub_fields=point,normal",
            "acacia-physics3d\tAcacia.Engine\tfield\tSwappedPoint\tpoint\t",
            "acacia-physics3d\tAcacia.Engine\tfield\tSwappedPoint\tnormal\t");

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
            rustPublicApiTsv: rustApi);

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
            "acacia-tree\tAcacia.Engine\tstruct\tTreeError\t\t",
            "acacia-net\tAcacia.Engine\tstruct\tNetError\t\t");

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
            rustPublicApiTsv: rustApi);

        Assert.DoesNotContain(
            diags,
            d => d.GetMessage().Contains("NetException") || d.GetMessage().Contains("NetError"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("TreeValueException"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("TreeError"));
    }

    [Fact]
    public async Task ModuleFreeFnAndConstMatchNamedStaticClassStrictly()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-physics2d\tAcacia.Engine\tfn\t\traycast\tmods=physics2d|fallible",
            "acacia-physics2d\tAcacia.Engine\tconst\t\tMAX_HITS\tmods=physics2d",
            "acacia-curve\tAcacia.Engine\tfn\t\tsample_linear\tmods=curve");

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
            rustPublicApiTsv: rustApi);

        Assert.DoesNotContain(
            diags,
            d => d.GetMessage().Contains("Physics2D")
                || d.GetMessage().Contains("raycast")
                || d.GetMessage().Contains("MAX_HITS"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("WrongClass"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("sample_linear"));
    }

    [Fact]
    public async Task AttributeMatchesRustDeriveAndProcMacroAttributes()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-script-rs-derive\tAcacia.Engine\tattribute\t\tscript\tproc_macro_attribute",
            "acacia-derive\tAcacia.Engine\tattribute\t\tcomponent\tderive_helper",
            "acacia-derive\tAcacia.Engine\tattribute\t\torphan_attr\tderive_helper");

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
            rustPublicApiTsv: rustApi);

        Assert.DoesNotContain(
            diags,
            d => d.GetMessage().Contains("ScriptAttribute") || d.GetMessage().Contains("ComponentAttribute"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("MissingRustAttribute"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("orphan_attr"));
    }

    [Fact]
    public async Task UnapprovedParticlesTypedGetSetStillFlagsAsApiBug()
    {
        string rustApi = string.Join(
            "\n",
            "acacia-vfx\tAcacia.Engine\tstruct\tParticleParameters\t\t",
            "acacia-vfx\tAcacia.Engine\tmethod\tParticleParameters\tget\tself|fallible",
            "acacia-vfx\tAcacia.Engine\tmethod\tParticleParameters\tset\tself");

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
            rustPublicApiTsv: rustApi);

        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("ParticleParameters.GetFloat"));
        Assert.Contains(diags, d => d.Id == "ACAAPI007" && d.GetMessage().Contains("ParticleParameters.SetFloat"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("ParticleParameters::get"));
        Assert.Contains(diags, d => d.Id == "ACAAPI008" && d.GetMessage().Contains("ParticleParameters::set"));
    }
}
