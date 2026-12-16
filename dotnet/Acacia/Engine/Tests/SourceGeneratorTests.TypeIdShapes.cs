using System.Collections.Immutable;
using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Every generator that emits a type id spells the type by one canonical name:
/// fully qualified, no <c>global::</c>, CLR names for special types, closed
/// generic arguments spelled the same way, nested types joined with <c>.</c>,
/// keyword escapes dropped, and a global-namespace type by its bare name.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string TypeIdShapesSource = """
        using System;
        using Acacia.Engine;
        using Acacia.Engine.Networking;
        using Acacia.Engine.Persistence;

        [Serializable]
        public sealed class ShapeAbility : Shapes.IAbility { public int Power; }

        [ServerOnly]
        public partial class ShapeScript : AcaciaScript
        {
            [Reference] public Shapes.IAbility? Ability;
            [Reference] public Shapes.IPair<int, string>? Pair;
        }

        public sealed class ShapeData : AcaciaDataAsset { public int Value; }

        [NetMessage]
        public struct ShapeMessage : INetMessage { public int Value; }

        [System.Serializable, Options]
        public partial class ShapeOptions { public int Value; }

        namespace Shapes
        {
            public interface IAbility { }
            public interface IPair<TA, TB> { }

            [Serializable]
            public sealed class Pair<TA, TB> : IPair<TA, TB> { public int Count; }

            public static class Outer
            {
                [Serializable]
                public sealed class Ability : IAbility { public int Power; }

                public sealed class Data : AcaciaDataAsset { public int Value; }

                [NetMessage]
                public struct Message : INetMessage { public int Value; }
            }

            [Serializable]
            public sealed class @event : IAbility { public int Power; }

            [ServerOnly]
            public partial class @class : AcaciaScript
            {
                [Reference] public IAbility? Ability;
            }

            public sealed class @string : AcaciaDataAsset { public int Value; }

            [NetMessage]
            public struct @struct : INetMessage { public int Value; }

            [System.Serializable, Options]
            public partial class @public { public int Value; }
        }
        """;

    /// <summary>
    /// The names pinned with the same ids in
    /// <c>crates/acacia-script-rs/src/tests/registry/type_id_golden.rs</c>.
    /// </summary>
    [Fact]
    public void TypeIdShapes_PinnedIdsMatchRust()
    {
        Assert.Equal(0xE21A17AEEF2591EEUL, XxHash64.HashUtf8("Shapes.Pair<System.Int32,System.String>"));
        Assert.Equal(0x8C4D21E6B32DF95FUL, XxHash64.HashUtf8("Shapes.Outer.Ability"));
        Assert.Equal(0x208E7E97442698C5UL, XxHash64.HashUtf8("Shapes.class"));
        Assert.Equal(0x4DA9981D5C1929E9UL, XxHash64.HashUtf8("ShapeScript"));
    }

    [Fact]
    public void TypeIdShapes_EverySiteSpellsTheCanonicalName()
    {
        JsonElement ecs = EcsManifest(TypeIdShapesSource);
        Assert.Equal(
            new[] { "ShapeScript", "Shapes.class" },
            NamesAndIds(ecs.GetProperty("types")).Select(entry => entry.Name)
        );
        Assert.Equal(
            new[] { "ShapeAbility", "Shapes.Outer.Ability", "Shapes.Pair<System.Int32,System.String>", "Shapes.event" },
            NamesAndIds(ecs.GetProperty("referenceTypes")).Select(entry => entry.Name)
        );

        GeneratorRunResult data = RunDataAssetGenerator(
            TypeIdShapesSource,
            out _,
            out ImmutableArray<Diagnostic> dataDiagnostics
        );
        Assert.DoesNotContain(dataDiagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string dataManifest = Assert
            .Single(data.GeneratedSources, g => g.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using (JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(dataManifest, "Json")))
        {
            Assert.Equal(
                new[] { "ShapeData", "Shapes.Outer.Data", "Shapes.string" },
                NamesAndIds(document.RootElement.GetProperty("types")).Select(entry => entry.Name)
            );
        }

        GeneratorRunResult net = RunNetworkingGenerator(
            TypeIdShapesSource,
            out _,
            out ImmutableArray<Diagnostic> netDiagnostics
        );
        Assert.DoesNotContain(netDiagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string netSource = string.Join("\n", net.GeneratedSources.Select(g => g.SourceText.ToString()));
        Assert.Equal(
            new[] { "ShapeMessage", "Shapes.Outer.Message", "Shapes.struct" },
            Regex
                .Matches(netSource, "new MessageEntry\\(0x([0-9A-F]{16})UL, \"([^\"]+)\"")
                .Select(match => CheckedName(match.Groups[2].Value, match.Groups[1].Value))
                .Order(StringComparer.Ordinal)
        );
        Assert.Equal(
            new[] { XxHash64.HashUtf8("ShapeScript"), XxHash64.HashUtf8("Shapes.class") }.Order(),
            Regex
                .Matches(netSource, "case 0x([0-9A-F]{16})UL: return 0;")
                .Select(match =>
                    ulong.Parse(match.Groups[1].Value, NumberStyles.HexNumber, CultureInfo.InvariantCulture)
                )
                .Order()
        );

        GeneratorRunResult persistence = RunPersistenceGenerator(
            TypeIdShapesSource,
            out _,
            out ImmutableArray<Diagnostic> persistenceDiagnostics
        );
        Assert.DoesNotContain(persistenceDiagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string persistenceSource = string.Join("\n", persistence.GeneratedSources.Select(g => g.SourceText.ToString()));
        Assert.Equal(
            new[] { ("ShapeOptions", "ShapeOptions"), ("Shapes.public", "public") },
            Regex
                .Matches(
                    persistenceSource,
                    "new "
                        + CompilerServicesPattern
                        + "PersistenceTypeSchema\\(\\s*\"([^\"]+)\",\\s*\"([^\"]+)\",\\s*0x([0-9A-F]{16})UL,"
                )
                .Select(match => (CheckedName(match.Groups[1].Value, match.Groups[3].Value), match.Groups[2].Value))
                .Order()
        );
    }

    /// <summary><paramref name="name"/>, after checking <paramref name="hexId"/> is its type id.</summary>
    private static string CheckedName(string name, string hexId)
    {
        Assert.Equal(XxHash64.HashUtf8(name), ulong.Parse(hexId, NumberStyles.HexNumber, CultureInfo.InvariantCulture));
        return name;
    }
}
