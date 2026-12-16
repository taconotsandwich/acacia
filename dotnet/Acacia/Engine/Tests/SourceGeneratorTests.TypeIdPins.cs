using System.Collections.Immutable;
using System.Globalization;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Pins the exact name strings the generators hash into type ids
/// (<c>xxh64(UTF-8 name, seed 0)</c>) and the ids themselves, per type shape.
/// Every site uses the canonical name: fully qualified without
/// <c>global::</c>, CLR names (<c>System.Int32</c>), nested types joined with
/// <c>.</c>. The same names and ids are pinned on the Rust side in
/// <c>crates/acacia-script-rs/src/tests/registry/type_id_golden.rs</c>.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string TypeIdBehaviourSource = """
        using System;
        using System.Collections.Generic;
        using Acacia.Engine;

        [Serializable]
        public sealed class GlobalAbility : TypeIdGame.IAbility { public int Power; }

        public partial class GlobalScript : AcaciaScript
        {
            [Reference] public TypeIdGame.IAbility? Ability;
        }

        namespace TypeIdGame
        {
            public interface IAbility { }
            public interface IBox<T> { }
            public interface IPair<TA, TB> { }

            [Serializable]
            public sealed class TopAbility : IAbility { public int Power; }

            public static class Shelf
            {
                [Serializable]
                public sealed class NestedAbility : IAbility { public int Power; }
            }

            [Serializable]
            public sealed class Box<T> : IBox<T> { public int Count; }

            public static class Outer<TOuter>
            {
                [Serializable]
                public sealed class Inner<TInner> : IPair<TOuter, TInner> { public int Count; }
            }

            public partial class Owner : AcaciaScript
            {
                [Reference] public IAbility? Ability;
                [Reference] public IBox<int>? Closed;
                [Reference] public IBox<List<int>>? GenericInGeneric;
                [Reference] public IPair<int, long>? NestedGeneric;
            }
        }
        """;

    [Fact]
    public void TypeIdPin_ScriptsHashTheirFullyQualifiedName()
    {
        JsonElement types = EcsManifest(TypeIdBehaviourSource).GetProperty("types");

        Assert.Equal(
            new[] { ("GlobalScript", 0x695D2C7A969B8124UL), ("TypeIdGame.Owner", 0x39DB3C661087CFBAUL) },
            NamesAndIds(types)
        );
    }

    [Fact]
    public void TypeIdPin_ReferenceImplementersHashTheirClrName()
    {
        JsonElement referenceTypes = EcsManifest(TypeIdBehaviourSource).GetProperty("referenceTypes");

        // No open generic definition is ever named; only closed constructions are.
        Assert.Equal(
            new[]
            {
                ("GlobalAbility", 0x0D250CCB8CD970DAUL),
                ("TypeIdGame.Box<System.Collections.Generic.List<System.Int32>>", 0x0B2D9CEAF458CB4EUL),
                ("TypeIdGame.Box<System.Int32>", 0x4F7D715B16759F1EUL),
                ("TypeIdGame.Outer<System.Int32>.Inner<System.Int64>", 0x6D68AC87AC4CB94AUL),
                ("TypeIdGame.Shelf.NestedAbility", 0x111981BFF1D1BCBFUL),
                ("TypeIdGame.TopAbility", 0x646114B8123AB2D7UL),
            },
            NamesAndIds(referenceTypes)
        );
    }

    [Fact]
    public void TypeIdPin_DataAssetsHashTheirFullyQualifiedName()
    {
        GeneratorRunResult result = RunDataAssetGenerator(
            """
            using Acacia.Engine;

            public sealed class GlobalData : AcaciaDataAsset { public int Value; }

            namespace TypeIdData
            {
                public sealed class TopData : AcaciaDataAsset { public int Value; }

                public static class Armory
                {
                    public sealed class Blade : AcaciaDataAsset { public int Damage; }
                }
            }
            """,
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        string manifest = Assert
            .Single(result.GeneratedSources, g => g.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
        JsonElement types = document.RootElement.GetProperty("types");

        Assert.Equal(
            new[]
            {
                ("GlobalData", 0xB1A47F766C9A0658UL),
                ("TypeIdData.Armory.Blade", 0x9FCA83253DB0CB39UL),
                ("TypeIdData.TopData", 0xCDAE1343D5B7B270UL),
            },
            NamesAndIds(types)
        );
        Assert.Equal(
            new[] { "Blade", "GlobalData", "TopData" },
            types.EnumerateArray().Select(type => type.GetProperty("name").GetString()!).Order(StringComparer.Ordinal)
        );
    }

    /// <summary>Nested and generic scripts get no id: the shape is a build error.</summary>
    [Fact]
    public void TypeIdPin_NestedAndGenericScriptsAreRejected()
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            """
            using Acacia.Engine;

            namespace TypeIdGame;

            public static class Shelf
            {
                public partial class NestedScript : AcaciaScript { public int Value; }
            }

            public partial class GenericScript<T> : AcaciaScript { public int Value; }
            """,
            out _,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.Equal(
            new[]
            {
                "ACACIA005 Error: Script class 'TypeIdGame.GenericScript<T>' must be a top-level non-generic class",
                "ACACIA005 Error: Script class 'TypeIdGame.Shelf.NestedScript' must be a top-level non-generic class",
            },
            diagnostics
                .Select(d => $"{d.Id} {d.Severity}: {d.GetMessage(CultureInfo.InvariantCulture)}")
                .Order(StringComparer.Ordinal)
        );
        Assert.DoesNotContain(result.GeneratedSources, g =>
            g.SourceText.ToString().Contains("NestedScript", StringComparison.Ordinal)
            || g.SourceText.ToString().Contains("GenericScript", StringComparison.Ordinal)
        );
    }

    private static JsonElement EcsManifest(string source)
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        string manifest = Assert
            .Single(result.GeneratedSources, g => g.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(ExtractGeneratedConstString(manifest, "Json"));
        return document.RootElement.Clone();
    }

    /// <summary>(fullName, typeId) sorted by name; each id is checked against the hash of its name.</summary>
    private static (string Name, ulong Id)[] NamesAndIds(JsonElement types)
    {
        (string Name, ulong Id)[] entries = types
            .EnumerateArray()
            .Select(type => (type.GetProperty("fullName").GetString()!, type.GetProperty("typeId").GetUInt64()))
            .OrderBy(entry => entry.Item1, StringComparer.Ordinal)
            .ToArray();
        foreach ((string name, ulong id) in entries)
            Assert.True(
                XxHash64.Hash(Encoding.UTF8.GetBytes(name)) == id,
                $"{name}: typeId {id:X16} is not the hash of its name"
            );
        return entries;
    }
}
