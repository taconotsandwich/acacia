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
}
