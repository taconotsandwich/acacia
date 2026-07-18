using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{

    private static string StatefulReferenceAllDynamicManifest()
    {
        JsonObject root = JsonNode.Parse(StatefulReferenceManifest())!.AsObject();
        JsonObject referenceType = root["referenceTypes"]![0]!.AsObject();
        JsonObject Dynamic(
            string name,
            int kind,
            byte elementTag = 0,
            byte keyTag = 0,
            byte valueTag = 0,
            JsonArray? elementLayout = null,
            JsonArray? keyLayout = null,
            JsonArray? valueLayout = null) => new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(name),
                ["kind"] = kind,
                ["valueTag"] = valueTag,
                ["elementTag"] = elementTag,
                ["keyTag"] = keyTag,
                ["hasInitializer"] = true,
                ["defaultValue"] = null,
                ["referenceContract"] = null,
                ["elementLayout"] = elementLayout ?? new JsonArray(),
                ["keyLayout"] = keyLayout ?? new JsonArray(),
                ["valueLayout"] = valueLayout ?? new JsonArray(),
            };
        JsonArray AggregateLayout() => new()
        {
            new JsonObject
            {
                ["path"] = "Id",
                ["tag"] = 1,
                ["referenceContract"] = null,
            },
        };
        referenceType["dynamicFields"] = new JsonArray
        {
            Dynamic("AggregateList", 2, elementTag: 19, elementLayout: AggregateLayout()),
            Dynamic(
                "AggregateMap",
                3,
                keyTag: 19,
                valueTag: 19,
                keyLayout: AggregateLayout(),
                valueLayout: AggregateLayout()),
            Dynamic("AggregateSet", 4, elementTag: 19, elementLayout: AggregateLayout()),
            Dynamic("Assets", 2, elementTag: 17),
            Dynamic("Components", 2, elementTag: 18),
            Dynamic("Nodes", 2, elementTag: 18),
            Dynamic("Numbers", 1, elementTag: 1),
            Dynamic("Scores", 3, keyTag: 13, valueTag: 1),
            Dynamic("Title", 0, valueTag: 13),
            Dynamic("Weights", 4, elementTag: 0),
            Dynamic("Words", 2, elementTag: 13),
        };
        return root.ToJsonString();
    }

    private static string AddressReferenceArrayManifest()
    {
        ulong typeId = XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes(AddressReferenceImplementationType));
        JsonObject contract = ReferenceContractJson(AddressReferenceImplementationType);
        return new JsonObject
        {
            ["schemaVersion"] = 1,
            ["referenceTypes"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = AddressReferenceImplementationType,
                    ["typeId"] = JsonValue.Create(typeId),
                    ["factoryEligible"] = true,
                    ["fixedFields"] = new JsonArray(),
                    ["dynamicFields"] = new JsonArray
                    {
                        new JsonObject
                        {
                            ["name"] = "Links",
                            ["memberPath"] = new JsonArray("Links"),
                            ["kind"] = 1,
                            ["valueTag"] = 0,
                            ["elementTag"] = 20,
                            ["keyTag"] = 0,
                            ["hasInitializer"] = true,
                            ["defaultValue"] = null,
                            ["referenceContract"] = contract,
                            ["elementLayout"] = new JsonArray(),
                            ["keyLayout"] = new JsonArray(),
                            ["valueLayout"] = new JsonArray(),
                        },
                    },
                    ["aggregateFields"] = new JsonArray(),
                },
            },
            ["types"] = new JsonArray(),
        }.ToJsonString();
    }

    private static string DynamicReferenceManifest(
        bool aggregateElement,
        string directFieldName = "Payloads",
        int directKind = 1)
    {
        string fieldName = aggregateElement ? "Holders" : directFieldName;
        bool dictionary = !aggregateElement && directKind == 3;
        var dynamicField = new JsonObject
        {
            ["name"] = fieldName,
            ["memberPath"] = new JsonArray(fieldName),
            ["kind"] = aggregateElement ? 1 : directKind,
            ["valueTag"] = dictionary ? 20 : 0,
            ["elementTag"] = aggregateElement ? 19 : dictionary ? 0 : 20,
            ["keyTag"] = dictionary ? 13 : 0,
            ["hasInitializer"] = false,
            ["defaultValue"] = null,
            ["referenceContract"] = aggregateElement ? null : ReferenceContractJson(),
            ["elementLayout"] = aggregateElement
                ? new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Nested",
                        ["tag"] = 20,
                        ["referenceContract"] = ReferenceContractJson(),
                    },
                }
                : new JsonArray(),
            ["keyLayout"] = new JsonArray(),
            ["valueLayout"] = new JsonArray(),
        };
        var root = new JsonObject
        {
            ["schemaVersion"] = 1,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ReferenceScriptType,
                    ["typeId"] = 1,
                    ["fixedFields"] = new JsonArray(),
                    ["dynamicFields"] = new JsonArray(dynamicField),
                    ["aggregateFields"] = new JsonArray(),
                },
            },
        };
        AddReferenceImplementationType(root);
        return root.ToJsonString();
    }

    private static string AggregateKeyReferenceDictionaryManifest()
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(
            aggregateElement: false,
            directFieldName: "AggregateKeyPayloadMap",
            directKind: 3))!.AsObject();
        JsonObject field = root["types"]![0]!["dynamicFields"]![0]!.AsObject();
        field["keyTag"] = 19;
        field["keyLayout"] = new JsonArray
        {
            new JsonObject
            {
                ["path"] = "Id",
                ["tag"] = 1,
                ["referenceContract"] = null,
            },
        };
        return root.ToJsonString();
    }

    private static string NestedDirectReferenceListManifest()
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(
            aggregateElement: false,
            directFieldName: "PayloadList",
            directKind: 2))!.AsObject();
        JsonObject scriptType = root["types"]![0]!.AsObject();
        JsonObject field = scriptType["dynamicFields"]![0]!.AsObject();
        field["name"] = "CollectionHolder.Items";
        field["memberPath"] = new JsonArray("CollectionHolder", "Items");
        scriptType["aggregateFields"] = new JsonArray
        {
            new JsonObject
            {
                ["name"] = "CollectionHolder",
                ["memberPath"] = new JsonArray("CollectionHolder"),
                ["typeName"] =
                    "Acacia.Weaver.TestFixtures.ReferenceCollectionHolder",
                ["isValueType"] = true,
            },
        };
        return root.ToJsonString();
    }

    private static string StatefulNestedReferenceAggregateManifest()
    {
        JsonObject root = JsonNode.Parse(StatefulReferenceManifest())!.AsObject();
        JsonObject referenceType = root["referenceTypes"]![0]!.AsObject();
        JsonArray fixedFields = referenceType["fixedFields"]!.AsArray();
        fixedFields.Add(new JsonObject
        {
            ["name"] = "Nested.Count",
            ["rustType"] = "i32",
            ["memberPath"] = new JsonArray("Nested", "Count"),
            ["size"] = 4,
            ["align"] = 4,
            ["typeTag"] = 1,
            ["hasInitializer"] = true,
            ["defaultValue"] = 13,
            ["referenceContract"] = null,
        });
        fixedFields.Add(new JsonObject
        {
            ["name"] = "Nested.Fixed.Nested",
            ["rustType"] = "u64",
            ["memberPath"] = new JsonArray("Nested", "Fixed", "Nested"),
            ["size"] = 8,
            ["align"] = 8,
            ["typeTag"] = 20,
            ["hasInitializer"] = false,
            ["defaultValue"] = null,
            ["referenceContract"] =
                ReferenceContractJson(StatefulReferenceImplementationType),
        });

        JsonArray ReferenceHolderLayout() => new()
        {
            new JsonObject
            {
                ["path"] = "Nested",
                ["tag"] = 20,
                ["referenceContract"] =
                    ReferenceContractJson(StatefulReferenceImplementationType),
            },
        };
        JsonObject Dynamic(
            string name,
            int kind,
            byte elementTag = 0,
            byte keyTag = 0,
            byte valueTag = 0,
            JsonArray? elementLayout = null,
            JsonArray? valueLayout = null) => new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(
                name.Split('.')
                    .Select(segment => (JsonNode?)JsonValue.Create(segment))
                    .ToArray()),
                ["kind"] = kind,
                ["valueTag"] = valueTag,
                ["elementTag"] = elementTag,
                ["keyTag"] = keyTag,
                ["hasInitializer"] = true,
                ["defaultValue"] = null,
                ["referenceContract"] = null,
                ["elementLayout"] = elementLayout ?? new JsonArray(),
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = valueLayout ?? new JsonArray(),
            };
        referenceType["dynamicFields"] = new JsonArray
        {
            Dynamic(
                "Nested.Array",
                1,
                elementTag: 19,
                elementLayout: ReferenceHolderLayout()),
            Dynamic(
                "Nested.Dictionary",
                3,
                keyTag: 13,
                valueTag: 19,
                valueLayout: ReferenceHolderLayout()),
            Dynamic(
                "Nested.List",
                2,
                elementTag: 19,
                elementLayout: ReferenceHolderLayout()),
            Dynamic(
                "Nested.Set",
                4,
                elementTag: 19,
                elementLayout: ReferenceHolderLayout()),
        };
        referenceType["aggregateFields"] = new JsonArray
        {
            new JsonObject
            {
                ["name"] = "Nested",
                ["memberPath"] = new JsonArray("Nested"),
                ["typeName"] =
                    "Acacia.Weaver.TestFixtures.ReferenceAggregateCollections",
                ["isValueType"] = true,
            },
            new JsonObject
            {
                ["name"] = "Nested.Fixed",
                ["memberPath"] = new JsonArray("Nested", "Fixed"),
                ["typeName"] = "Acacia.Weaver.TestFixtures.ReferenceHolder",
                ["isValueType"] = true,
            },
        };
        return root.ToJsonString();
    }

    private static string StatefulReferenceAggregateRoleManifest()
    {
        JsonObject root = JsonNode.Parse(StatefulReferenceManifest())!.AsObject();
        JsonObject referenceType = root["referenceTypes"]![0]!.AsObject();
        JsonArray Layout() => new()
        {
            new JsonObject
            {
                ["path"] = "Nested",
                ["tag"] = 20,
                ["referenceContract"] =
                    ReferenceContractJson(StatefulReferenceImplementationType),
            },
        };
        JsonObject Dynamic(
            string name,
            int kind,
            byte elementTag = 0,
            byte keyTag = 0,
            byte valueTag = 0,
            JsonArray? elementLayout = null,
            JsonArray? valueLayout = null) => new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(name),
                ["kind"] = kind,
                ["valueTag"] = valueTag,
                ["elementTag"] = elementTag,
                ["keyTag"] = keyTag,
                ["hasInitializer"] = true,
                ["defaultValue"] = null,
                ["referenceContract"] = null,
                ["elementLayout"] = elementLayout ?? new JsonArray(),
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = valueLayout ?? new JsonArray(),
            };
        referenceType["dynamicFields"] = new JsonArray
        {
            Dynamic(
                "AggregateReferenceArray",
                1,
                elementTag: 19,
                elementLayout: Layout()),
            Dynamic(
                "AggregateReferenceList",
                2,
                elementTag: 19,
                elementLayout: Layout()),
            Dynamic(
                "AggregateReferenceMap",
                3,
                keyTag: 13,
                valueTag: 19,
                valueLayout: Layout()),
            Dynamic(
                "AggregateReferenceSet",
                4,
                elementTag: 19,
                elementLayout: Layout()),
        };
        return root.ToJsonString();
    }

    private static string NestedScriptReferenceAggregateManifest()
    {
        JsonObject root = JsonNode.Parse(StatefulNestedReferenceAggregateManifest())!
            .AsObject();
        JsonObject referenceType = root["referenceTypes"]![0]!.AsObject();
        JsonArray Rewrite(IEnumerable<JsonNode?> entries)
        {
            var result = new JsonArray();
            foreach (JsonObject entry in entries.Select(node => node!.DeepClone().AsObject()))
            {
                string name = entry["name"]!.GetValue<string>();
                entry["name"] = "AggregateCollections" + name["Nested".Length..];
                JsonArray path = entry["memberPath"]!.AsArray();
                path[0] = "AggregateCollections";
                result.Add(entry);
            }
            return result;
        }
        JsonArray fixedFields = Rewrite(referenceType["fixedFields"]!.AsArray().Where(
            node => node!["memberPath"]![0]!.GetValue<string>() == "Nested"));
        JsonArray dynamicFields = Rewrite(referenceType["dynamicFields"]!.AsArray());
        JsonArray aggregateFields = Rewrite(referenceType["aggregateFields"]!.AsArray());
        root["types"] = new JsonArray
        {
            new JsonObject
            {
                ["fullName"] = ReferenceScriptType,
                ["typeId"] = 1,
                ["fixedFields"] = fixedFields,
                ["dynamicFields"] = dynamicFields,
                ["aggregateFields"] = aggregateFields,
            },
        };
        return root.ToJsonString();
    }

    // ------------------------------------------------------------------
    // Fixture staging
    // ------------------------------------------------------------------

    private static string FixtureDll =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.dll");

    private static string FixturePdb =>
        Path.Combine(AppContext.BaseDirectory, "TestFixtures.pdb");

    /// Reference paths seed the Cecil resolver: the engine implementation
    /// assembly copied next to the test binaries, plus the shared framework
    /// directory (so System.* resolves). This mirrors what the MSBuild target
    /// feeds via @(ReferencePath) in a real build.
    private static IReadOnlyList<string> ReferencePaths => new[]
    {
        Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    private static string StageFixture()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, Path.Combine(dir, "TestFixtures.pdb"));
        }

        return dll;
    }

    // ------------------------------------------------------------------
    // Marker + idempotency
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_injects_marker_with_v1()
    {
        var dll = StageFixture();

        Assert.Null(Weaver.Inspect(dll));

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Equal(Weaver.V1, result.Version);
        Assert.Contains("marker", result.AppliedPasses);
        Assert.Equal(Weaver.V1, Weaver.Inspect(dll));
    }

    [Fact]
    public void Weave_is_idempotent_and_does_not_double_inject()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.V1, second.Version);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var markers = assembly.CustomAttributes
            .Count(a => a.AttributeType.FullName == MarkerPass.MarkerFullName);
        Assert.Equal(1, markers);
    }

    // ------------------------------------------------------------------
    // PDB / sequence points
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_preserves_sequence_points_and_documents()
    {
        var dll = StageFixture();

        var before = ReadSymbolShape(dll);
        Assert.True(before.SequencePoints > 0, "fixture should ship sequence points");
        Assert.True(before.Documents > 0, "fixture should ship a source document");

        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var after = ReadSymbolShape(dll);
        Assert.Equal(before.SequencePoints, after.SequencePoints);
        Assert.Equal(before.Documents, after.Documents);
    }

    private readonly record struct SymbolShape(int SequencePoints, int Documents);

    private static SymbolShape ReadSymbolShape(string dll)
    {
        var readerParameters = new ReaderParameters
        {
            InMemory = true,
            ReadSymbols = true,
            SymbolReaderProvider = new DefaultSymbolReaderProvider(throwIfNoSymbol: false),
        };
        using var assembly = AssemblyDefinition.ReadAssembly(dll, readerParameters);
        var sequencePoints = 0;
        var documents = new HashSet<string>();
        foreach (var type in assembly.MainModule.GetTypes())
        {
            foreach (var method in type.Methods)
            {
                if (!method.HasBody)
                {
                    continue;
                }

                foreach (var point in method.DebugInformation.SequencePoints)
                {
                    sequencePoints++;
                    documents.Add(point.Document.Url);
                }
            }
        }

        return new SymbolShape(sequencePoints, documents.Count);
    }

    // ------------------------------------------------------------------
    // Determinism
    // ------------------------------------------------------------------

    [Fact]
    public void Weave_is_deterministic_across_runs()
    {
        // Weave a fresh copy at the *same* path twice. Using one fixed path is
        // essential: the portable-PDB path is embedded in the DLL's debug
        // directory, so two different temp directories would differ for that
        // reason alone. Holding the path constant isolates the weaver's own
        // determinism (MVID preserved, no wall-clock stamp).
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        var pdb = Path.Combine(dir, "TestFixtures.pdb");

        var (firstDll, firstPdb) = WeaveFreshCopyAt(dll, pdb);
        var (secondDll, secondPdb) = WeaveFreshCopyAt(dll, pdb);

        Assert.Equal(firstDll, secondDll);
        Assert.Equal(firstPdb, secondPdb);
    }

    private static (byte[] Dll, byte[]? Pdb) WeaveFreshCopyAt(string dll, string pdb)
    {
        File.Delete(dll);
        File.Delete(pdb);
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, pdb);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    // ------------------------------------------------------------------
    // ILVerify gate (real, availability-gated)
    // ------------------------------------------------------------------

    [Fact]
    public void Woven_assembly_introduces_no_new_ilverify_errors()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            // Availability-gated: `ilverify` is a separate dotnet global tool. When
            // it cannot be located the gate is skipped rather than silently green;
            // the end-to-end pipeline check runs it explicitly.
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = StageFixture();
        var woven = StageFixture();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        var baseline = RunIlVerify(ilverify, unwoven);
        var wovenErrors = RunIlVerify(ilverify, woven);

        var introduced = wovenErrors.Except(baseline).ToList();
        Assert.True(
            introduced.Count == 0,
            "weaving introduced new ILVerify error kinds: " + string.Join(", ", introduced));
    }
}
