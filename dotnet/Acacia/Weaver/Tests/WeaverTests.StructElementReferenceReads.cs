using System.Runtime.Loader;
using System.Text.Json.Nodes;
using Acacia.Shared;
using Mono.Cecil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private const string ChainReferenceImplementationType = "Acacia.Weaver.TestFixtures.ReferenceChainNode";
    private const string ChainReferenceScriptType = "Acacia.Weaver.TestFixtures.ReferenceChainScript";

    private static string ReferenceChainManifest()
    {
        ulong typeId = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(ChainReferenceImplementationType));
        JsonObject Contract() =>
            new()
            {
                ["declaredType"] = ChainReferenceImplementationType,
                ["implementers"] = new JsonArray
                {
                    new JsonObject
                    {
                        ["fullName"] = ChainReferenceImplementationType,
                        ["typeId"] = JsonValue.Create(typeId),
                    },
                },
            };
        JsonObject LinkArray(string name, bool hasInitializer) =>
            new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(name),
                ["kind"] = 1,
                ["valueTag"] = 0,
                ["elementTag"] = 19,
                ["keyTag"] = 0,
                ["hasInitializer"] = hasInitializer,
                ["defaultValue"] = null,
                ["referenceContract"] = null,
                ["elementLayout"] = new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Target",
                        ["tag"] = 20,
                        ["referenceContract"] = Contract(),
                    },
                },
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            };
        return new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ChainReferenceImplementationType,
                    ["typeId"] = JsonValue.Create(typeId),
                    ["factoryEligible"] = true,
                    ["fixedFields"] = new JsonArray
                    {
                        new JsonObject
                        {
                            ["name"] = "Count",
                            ["rustType"] = "i32",
                            ["memberPath"] = new JsonArray("Count"),
                            ["size"] = 4,
                            ["align"] = 4,
                            ["typeTag"] = 1,
                            ["hasInitializer"] = true,
                            ["defaultValue"] = 3,
                            ["referenceContract"] = null,
                        },
                        new JsonObject
                        {
                            ["name"] = "Head.Target",
                            ["rustType"] = "u64",
                            ["memberPath"] = new JsonArray("Head", "Target"),
                            ["size"] = 8,
                            ["align"] = 8,
                            ["typeTag"] = 20,
                            ["hasInitializer"] = false,
                            ["defaultValue"] = null,
                            ["referenceContract"] = Contract(),
                        },
                    },
                    ["dynamicFields"] = new JsonArray(LinkArray("Chain", hasInitializer: true)),
                    ["aggregateFields"] = new JsonArray
                    {
                        new JsonObject
                        {
                            ["name"] = "Head",
                            ["memberPath"] = new JsonArray("Head"),
                            ["typeName"] = "Acacia.Weaver.TestFixtures.ReferenceChainLink",
                            ["isValueType"] = true,
                        },
                    },
                },
            },
            ["types"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ChainReferenceScriptType,
                    ["typeId"] = 1,
                    ["fixedFields"] = new JsonArray(),
                    ["dynamicFields"] = new JsonArray(LinkArray("Links", hasInitializer: false)),
                    ["aggregateFields"] = new JsonArray(),
                },
            },
        }.ToJsonString();
    }

    [Fact]
    public void reference_slot_read_through_aggregate_address_weaves_in_branches()
    {
        IlVerifyInvocation? ilverify = FindIlVerify();
        var unwoven = StageAggregateCompilerFixture(ReferenceChainManifest());
        var woven = StageAggregateCompilerFixture(ReferenceChainManifest());

        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        using (var assembly = AssemblyDefinition.ReadAssembly(woven))
        {
            TypeDefinition node = assembly.MainModule.GetType(ChainReferenceImplementationType);
            foreach (
                string name in new[]
                {
                    "LinkedAnd",
                    "LinkedOr",
                    "LinkedChoice",
                    "LinkedIf",
                    "LinkedCount",
                    "BumpLinkedCount",
                }
            )
            {
                MethodDefinition method = node.Methods.Single(candidate => candidate.Name == name);
                Assert.Equal(1, CountCalls(method.Body.Instructions, "<Chain>k__ReferenceArrayGet"));
                Assert.Equal(0, CountCalls(method.Body.Instructions, "<Chain>k__ReferenceArraySet"));
            }
            Assert.Equal(
                1,
                CountCalls(
                    node.Methods.Single(method => method.Name == "Link").Body.Instructions,
                    "<Chain>k__ReferenceArraySet"
                )
            );
        }

        if (ilverify is not null)
        {
            Assert.Empty(RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)));
        }
    }

    [Fact]
    public void reference_slot_read_through_aggregate_address_returns_the_live_referent()
    {
        var dll = StageAggregateCompilerFixture(ReferenceChainManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-chain-" + Guid.NewGuid().ToString("N"),
            isCollectible: true
        );
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            Type nodeType = loadContext
                .LoadFromAssemblyPath(dll)
                .GetType(ChainReferenceImplementationType, throwOnError: true)!;
            object root = Activator.CreateInstance(nodeType)!;
            object child = Activator.CreateInstance(nodeType)!;
            object other = Activator.CreateInstance(nodeType)!;
            object? Call(string name, params object?[] arguments) => nodeType.GetMethod(name)!.Invoke(root, arguments);

            Assert.Equal(-1, Call("LinkedCount"));
            Call("Link", 0, child);
            Call("LinkHead", child);

            Assert.Equal(true, Call("LinkedAnd", child, true, true, true));
            Assert.Equal(false, Call("LinkedAnd", other, true, true, true));
            Assert.Equal(false, Call("LinkedAnd", child, true, false, true));
            Assert.Equal(false, Call("LinkedAnd", child, true, true, false));
            Assert.Equal(true, Call("LinkedOr", child, false));
            Assert.Equal(false, Call("LinkedOr", other, false));
            Assert.Equal(true, Call("LinkedOr", other, true));
            Assert.Equal(1, Call("LinkedChoice", child));
            Assert.Equal(2, Call("LinkedChoice", other));
            Assert.Equal(1, Call("LinkedIf", child));
            Assert.Equal(0, Call("LinkedIf", other));
            Assert.Equal(true, Call("HeadAnd", child, true, true));
            Assert.Equal(false, Call("HeadAnd", other, true, true));

            Assert.Equal(3, Call("LinkedCount"));
            Call("BumpLinkedCount");
            Assert.Equal(4, nodeType.GetMethod("ReadCount")!.Invoke(child, null));
            Assert.Equal(4, Call("LinkedCount"));
            Assert.Equal(3, Call("ReadCount"));
        }
        finally
        {
            loadContext.Unload();
        }
    }
}
