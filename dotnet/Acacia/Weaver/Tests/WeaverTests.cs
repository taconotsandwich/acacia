using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Runtime.Loader;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Acacia.Weaver;
using Acacia.Weaver.Passes;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed class WeaverTests
{
    private static object CaptureReferenceGraph(object root)
    {
        Type graphType = typeof(Acacia.Engine.AcaciaScript).Assembly.GetType(
            "Acacia.Engine.ScriptReferenceGraphCapture",
            throwOnError: true)!;
        object graph = Activator.CreateInstance(
            graphType,
            System.Reflection.BindingFlags.Instance |
            System.Reflection.BindingFlags.NonPublic,
            binder: null,
            args: new object[] { 1UL, 0UL },
            culture: null)!;
        return graphType.GetMethod(
            "Capture",
            System.Reflection.BindingFlags.Instance |
            System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
    }

    private static string WithSchema4Aliases(string json)
    {
        JsonObject root = JsonNode.Parse(json)!.AsObject();
        int schemaVersion = root["schemaVersion"]!.GetValue<int>();
        if (schemaVersion is not 3 and not 4 and not 5)
            return json;
        root["schemaVersion"] = 5;
        root["referenceTypes"] ??= new JsonArray();
        foreach (JsonNode? typeNode in root["types"]!.AsArray()
                     .Concat(root["referenceTypes"]!.AsArray()))
        {
            JsonObject type = typeNode!.AsObject();
            type["typeAliases"] ??= new JsonArray();
            AddFieldAliases(type, "fixedFields");
            AddFieldAliases(type, "dynamicFields");
            AddFieldAliases(type, "aggregateFields");
            foreach (JsonNode? fieldNode in type["dynamicFields"]?.AsArray() ?? new JsonArray())
            {
                JsonObject field = fieldNode!.AsObject();
                field["referenceContract"] ??= null;
                AddLayoutAliases(field, "elementLayout");
                AddLayoutAliases(field, "keyLayout");
                AddLayoutAliases(field, "valueLayout");
            }
        }
        return root.ToJsonString();

        static void AddFieldAliases(JsonObject type, string property)
        {
            foreach (JsonNode? fieldNode in type[property]?.AsArray() ?? new JsonArray())
            {
                fieldNode!.AsObject()["aliases"] ??= new JsonArray();
                if (property is "fixedFields")
                    fieldNode.AsObject()["referenceContract"] ??= null;
            }
        }

        static void AddLayoutAliases(JsonObject field, string property)
        {
            foreach (JsonNode? leafNode in field[property]?.AsArray() ?? new JsonArray())
            {
                leafNode!.AsObject()["aliases"] ??= new JsonArray();
                leafNode.AsObject()["referenceContract"] ??= null;
            }
        }
    }

    private static void WriteSchema4FixtureAssembly(AssemblyDefinition assembly, string path)
    {
        TypeDefinition? manifest = assembly.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        FieldDefinition? json = manifest?.Fields.FirstOrDefault(field =>
            field.Name == "Json" && field.IsLiteral);
        if (json?.Constant is string text)
            json.Constant = WithSchema4Aliases(text);
        assembly.Write(path);
    }

    private static void ReplaceManifestJsonRaw(string path, string manifestJson)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(
            path,
            new ReaderParameters { InMemory = true });
        TypeDefinition manifest = assembly.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        FieldDefinition json = manifest.Fields.Single(field => field.Name == "Json" && field.IsLiteral);
        json.Constant = manifestJson;
        assembly.Write(path);
    }

    private const string ReferenceContractType =
        "Acacia.Weaver.TestFixtures.IReferencePayload";
    private const string ReferenceImplementationType =
        "Acacia.Weaver.TestFixtures.ReferencePayload";
    private const string ReferenceScriptType =
        "Acacia.Weaver.TestFixtures.ReferenceScript";
    private const string StatefulReferenceImplementationType =
        "Acacia.Weaver.TestFixtures.StatefulReferencePayload";
    private const string UnrelatedReferenceImplementationType =
        "Acacia.Weaver.TestFixtures.UnrelatedReferencePayload";
    private const string AddressReferenceImplementationType =
        "Acacia.Weaver.TestFixtures.AddressReferencePayload";
    private const string ForgedReferenceImplementationType =
        "Acacia.Weaver.TestFixtures.ForgedReferencePayload";

    private static JsonObject ReferenceContractJson(
        string implementationType = ReferenceImplementationType)
    {
        ulong typeId = XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes(implementationType));
        return new JsonObject
        {
            ["declaredType"] = ReferenceContractType,
            ["implementers"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = implementationType,
                    ["typeId"] = JsonValue.Create(typeId),
                },
            },
        };
    }

    private static void AddReferenceImplementationType(
        JsonObject root,
        string implementationType = ReferenceImplementationType)
    {
        ulong typeId = XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes(implementationType));
        root["referenceTypes"]!.AsArray().Add(new JsonObject
        {
            ["fullName"] = implementationType,
            ["typeId"] = JsonValue.Create(typeId),
            ["typeAliases"] = new JsonArray(),
            ["factoryEligible"] = true,
            ["fixedFields"] = new JsonArray(),
            ["dynamicFields"] = new JsonArray(),
            ["aggregateFields"] = new JsonArray(),
        });
    }

    private static string DirectReferenceManifest()
    {
        var root = new JsonObject
        {
            ["schemaVersion"] = 5,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ReferenceScriptType,
                    ["typeId"] = 1,
                    ["typeAliases"] = new JsonArray(),
                    ["fixedFields"] = new JsonArray
                    {
                        new JsonObject
                        {
                            ["name"] = "Payload",
                            ["rustType"] = "u64",
                            ["memberPath"] = new JsonArray("Payload"),
                            ["size"] = 8,
                            ["align"] = 8,
                            ["typeTag"] = 20,
                            ["hasInitializer"] = false,
                            ["defaultValue"] = null,
                            ["aliases"] = new JsonArray(),
                            ["referenceContract"] = ReferenceContractJson(),
                        },
                    },
                    ["dynamicFields"] = new JsonArray(),
                    ["aggregateFields"] = new JsonArray(),
                },
            },
        };
        AddReferenceImplementationType(root);
        return root.ToJsonString();
    }

    private static string NestedFixedReferenceManifest()
    {
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject scriptType = root["types"]![0]!.AsObject();
        JsonObject field = scriptType["fixedFields"]![0]!.AsObject();
        field["name"] = "Holder.Nested";
        field["memberPath"] = new JsonArray("Holder", "Nested");
        scriptType["aggregateFields"] = new JsonArray
        {
            new JsonObject
            {
                ["name"] = "Holder",
                ["memberPath"] = new JsonArray("Holder"),
                ["aliases"] = new JsonArray(),
                ["typeName"] =
                    "Acacia.Weaver.TestFixtures.ReferenceHolder",
                ["isValueType"] = true,
            },
        };
        return root.ToJsonString();
    }

    private static string StatefulReferenceManifest()
    {
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject scriptField = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        scriptField["referenceContract"] =
            ReferenceContractJson(StatefulReferenceImplementationType);
        ulong typeId = XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes(StatefulReferenceImplementationType));
        root["referenceTypes"] = new JsonArray
        {
            new JsonObject
            {
                ["fullName"] = StatefulReferenceImplementationType,
                ["typeId"] = JsonValue.Create(typeId),
                ["typeAliases"] = new JsonArray(),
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
                        ["defaultValue"] = 7,
                        ["aliases"] = new JsonArray(),
                        ["referenceContract"] = null,
                    },
                    new JsonObject
                    {
                        ["name"] = "Next",
                        ["rustType"] = "u64",
                        ["memberPath"] = new JsonArray("Next"),
                        ["size"] = 8,
                        ["align"] = 8,
                        ["typeTag"] = 20,
                        ["hasInitializer"] = false,
                        ["defaultValue"] = null,
                        ["aliases"] = new JsonArray(),
                        ["referenceContract"] =
                            ReferenceContractJson(StatefulReferenceImplementationType),
                    },
                },
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            },
        };
        return root.ToJsonString();
    }

    private static string GenericClosedReferenceManifest()
    {
        const string intType =
            "Acacia.Weaver.TestFixtures.GenericReferencePayload<System.Int32>";
        const string longType =
            "Acacia.Weaver.TestFixtures.GenericReferencePayload<System.Int64>";
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(intType, longType);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] = contract.DeepClone();
        root["referenceTypes"] = new JsonArray(
            GenericReferenceType(intType, tag: 1, size: 4, align: 4),
            GenericReferenceType(longType, tag: 4, size: 8, align: 8));
        return root.ToJsonString();

        static JsonObject GenericReferenceType(
            string fullName,
            byte tag,
            int size,
            int align) => new()
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(
                System.Text.Encoding.UTF8.GetBytes(fullName))),
                ["typeAliases"] = new JsonArray(),
                ["factoryEligible"] = true,
                ["fixedFields"] = new JsonArray(
                FixedField("Value", tag, size, align, hasInitializer: true),
                FixedField("Tail", 1, 4, 4, hasInitializer: true)),
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            };
    }

    private static string NestedGenericReferenceManifest()
    {
        const string nestedType =
            "Acacia.Weaver.TestFixtures.GenericReferenceContainer<System.Int32>.Payload<Acacia.Weaver.TestFixtures.GenericReferencePayload<System.Int64>>";
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(nestedType);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] =
            contract.DeepClone();
        root["referenceTypes"] = new JsonArray(new JsonObject
        {
            ["fullName"] = nestedType,
            ["typeId"] = JsonValue.Create(XxHash64.Hash(
                System.Text.Encoding.UTF8.GetBytes(nestedType))),
            ["typeAliases"] = new JsonArray(),
            ["factoryEligible"] = true,
            ["fixedFields"] = new JsonArray(
                FixedField("Count", 1, 4, 4, hasInitializer: true)),
            ["dynamicFields"] = new JsonArray(),
            ["aggregateFields"] = new JsonArray(),
        });
        return root.ToJsonString();
    }

    private static string InheritedReferenceManifest()
    {
        const string typeA = "Acacia.Weaver.TestFixtures.InheritedReferenceA";
        const string typeB = "Acacia.Weaver.TestFixtures.InheritedReferenceB";
        const string concreteBase =
            "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase";
        const string concreteDerived =
            "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived";
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(
            typeA,
            typeB,
            concreteBase,
            concreteDerived);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] =
            contract.DeepClone();
        root["referenceTypes"] = new JsonArray(
            Concrete(concreteBase, derived: false),
            Concrete(concreteDerived, derived: true),
            Descendant(typeA, "ACount", 1, 4, 4),
            Descendant(typeB, "BCount", 4, 8, 8));
        return root.ToJsonString();

        JsonObject Descendant(
            string fullName,
            string leafName,
            byte leafTag,
            int leafSize,
            int leafAlign) => new()
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(
                System.Text.Encoding.UTF8.GetBytes(fullName))),
                ["typeAliases"] = new JsonArray(),
                ["factoryEligible"] = true,
                ["fixedFields"] = new JsonArray(
                FixedField("BaseCount", 1, 4, 4, hasInitializer: true),
                new JsonObject
                {
                    ["name"] = "BaseHolder.Nested",
                    ["rustType"] = "u64",
                    ["memberPath"] = new JsonArray("BaseHolder", "Nested"),
                    ["size"] = 8,
                    ["align"] = 8,
                    ["typeTag"] = 20,
                    ["hasInitializer"] = false,
                    ["defaultValue"] = null,
                    ["aliases"] = new JsonArray(),
                    ["referenceContract"] = contract.DeepClone(),
                },
                FixedField(leafName, leafTag, leafSize, leafAlign, hasInitializer: true)),
                ["dynamicFields"] = new JsonArray(
                DynamicString("BaseTitle"),
                new JsonObject
                {
                    ["name"] = "BaseLinks",
                    ["memberPath"] = new JsonArray("BaseLinks"),
                    ["kind"] = 2,
                    ["valueTag"] = 0,
                    ["elementTag"] = 20,
                    ["keyTag"] = 0,
                    ["hasInitializer"] = true,
                    ["defaultValue"] = null,
                    ["aliases"] = new JsonArray(),
                    ["referenceContract"] = contract.DeepClone(),
                    ["elementLayout"] = new JsonArray(),
                    ["keyLayout"] = new JsonArray(),
                    ["valueLayout"] = new JsonArray(),
                }),
                ["aggregateFields"] = new JsonArray(new JsonObject
                {
                    ["name"] = "BaseHolder",
                    ["memberPath"] = new JsonArray("BaseHolder"),
                    ["aliases"] = new JsonArray(),
                    ["typeName"] = "Acacia.Weaver.TestFixtures.ReferenceHolder",
                    ["isValueType"] = true,
                }),
            };

        static JsonObject Concrete(string fullName, bool derived)
        {
            JsonArray fields = new(FixedField(
                "SharedCount", 1, 4, 4, hasInitializer: true));
            if (derived)
                fields.Add(FixedField("DerivedCount", 4, 8, 8, hasInitializer: true));
            return new JsonObject
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(
                    System.Text.Encoding.UTF8.GetBytes(fullName))),
                ["typeAliases"] = new JsonArray(),
                ["factoryEligible"] = true,
                ["fixedFields"] = fields,
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            };
        }
    }

    private static JsonObject ReferenceContractFor(params string[] implementers) => new()
    {
        ["declaredType"] = ReferenceContractType,
        ["implementers"] = new JsonArray(implementers
            .OrderBy(fullName => fullName, StringComparer.Ordinal)
            .Select(fullName =>
            (JsonNode)new JsonObject
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(
                    System.Text.Encoding.UTF8.GetBytes(fullName))),
            }).ToArray()),
    };

    private static JsonObject FixedField(
        string name,
        byte tag,
        int size,
        int align,
        bool hasInitializer) => new()
        {
            ["name"] = name,
            ["rustType"] = tag switch
            {
                1 => "i32",
                4 => "i64",
                _ => "value",
            },
            ["memberPath"] = new JsonArray(name),
            ["size"] = size,
            ["align"] = align,
            ["typeTag"] = tag,
            ["hasInitializer"] = hasInitializer,
            ["defaultValue"] = null,
            ["aliases"] = new JsonArray(),
            ["referenceContract"] = null,
        };

    private static JsonObject DynamicString(string name) => new()
    {
        ["name"] = name,
        ["memberPath"] = new JsonArray(name),
        ["kind"] = 0,
        ["valueTag"] = 13,
        ["elementTag"] = 0,
        ["keyTag"] = 0,
        ["hasInitializer"] = true,
        ["defaultValue"] = null,
        ["aliases"] = new JsonArray(),
        ["referenceContract"] = null,
        ["elementLayout"] = new JsonArray(),
        ["keyLayout"] = new JsonArray(),
        ["valueLayout"] = new JsonArray(),
    };

    private static string StatefulReferenceCollectionManifest()
    {
        JsonObject root = JsonNode.Parse(StatefulReferenceManifest())!.AsObject();
        JsonObject referenceType = root["referenceTypes"]![0]!.AsObject();
        JsonObject DirectCollection(
            string name,
            int kind,
            byte elementTag,
            byte keyTag,
            byte valueTag,
            JsonArray? keyLayout = null) => new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(name),
                ["kind"] = kind,
                ["valueTag"] = valueTag,
                ["elementTag"] = elementTag,
                ["keyTag"] = keyTag,
                ["hasInitializer"] = true,
                ["defaultValue"] = null,
                ["aliases"] = new JsonArray(),
                ["referenceContract"] =
                ReferenceContractJson(StatefulReferenceImplementationType),
                ["elementLayout"] = new JsonArray(),
                ["keyLayout"] = keyLayout ?? new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            };
        referenceType["dynamicFields"] = new JsonArray
        {
            DirectCollection("ByKey", 3, 0, 19, 20, new JsonArray
            {
                new JsonObject
                {
                    ["path"] = "Id",
                    ["tag"] = 1,
                    ["aliases"] = new JsonArray(),
                    ["referenceContract"] = null,
                },
            }),
            DirectCollection("Items", 2, 20, 0, 0),
            DirectCollection("Links", 1, 20, 0, 0),
            DirectCollection("Named", 3, 0, 13, 20),
            DirectCollection("Unique", 4, 20, 0, 0),
        };
        return root.ToJsonString();
    }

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
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
            ["schemaVersion"] = 5,
            ["referenceTypes"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = AddressReferenceImplementationType,
                    ["typeId"] = JsonValue.Create(typeId),
                    ["typeAliases"] = new JsonArray(),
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
                            ["aliases"] = new JsonArray(),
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
            ["aliases"] = new JsonArray(),
            ["referenceContract"] = aggregateElement ? null : ReferenceContractJson(),
            ["elementLayout"] = aggregateElement
                ? new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Nested",
                        ["tag"] = 20,
                        ["aliases"] = new JsonArray(),
                        ["referenceContract"] = ReferenceContractJson(),
                    },
                }
                : new JsonArray(),
            ["keyLayout"] = new JsonArray(),
            ["valueLayout"] = new JsonArray(),
        };
        var root = new JsonObject
        {
            ["schemaVersion"] = 5,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ReferenceScriptType,
                    ["typeId"] = 1,
                    ["typeAliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
            ["aliases"] = new JsonArray(),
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
            ["aliases"] = new JsonArray(),
            ["referenceContract"] =
                ReferenceContractJson(StatefulReferenceImplementationType),
        });

        JsonArray ReferenceHolderLayout() => new()
        {
            new JsonObject
            {
                ["path"] = "Nested",
                ["tag"] = 20,
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
                ["typeName"] =
                    "Acacia.Weaver.TestFixtures.ReferenceAggregateCollections",
                ["isValueType"] = true,
            },
            new JsonObject
            {
                ["name"] = "Nested.Fixed",
                ["memberPath"] = new JsonArray("Nested", "Fixed"),
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
                ["aliases"] = new JsonArray(),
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
                ["typeAliases"] = new JsonArray(),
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
    public void Weave_injects_marker_with_current_version()
    {
        var dll = StageFixture();

        Assert.Null(Weaver.Inspect(dll));

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Equal(Weaver.Version, result.Version);
        Assert.Contains("marker", result.AppliedPasses);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));
    }

    [Fact]
    public void Weave_is_idempotent_and_does_not_double_inject()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.Version, second.Version);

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

    private static string? FindIlVerify()
    {
        var candidates = new List<string>();
        var home = Environment.GetEnvironmentVariable("HOME");
        if (!string.IsNullOrEmpty(home))
        {
            candidates.Add(Path.Combine(home, ".dotnet", "tools", "ilverify"));
        }

        var pathVar = Environment.GetEnvironmentVariable("PATH") ?? string.Empty;
        foreach (var dir in pathVar.Split(Path.PathSeparator))
        {
            if (!string.IsNullOrEmpty(dir))
            {
                candidates.Add(Path.Combine(dir, "ilverify"));
            }
        }

        return candidates.FirstOrDefault(File.Exists);
    }

    private static ISet<string> RunIlVerify(string ilverify, string assembly)
    {
        var runtimeDir = RuntimeEnvironment.GetRuntimeDirectory();
        var assemblyDir = Path.GetDirectoryName(assembly)!;
        var startInfo = new ProcessStartInfo(ilverify)
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
        };
        startInfo.ArgumentList.Add(assembly);
        startInfo.ArgumentList.Add("-r");
        startInfo.ArgumentList.Add(Path.Combine(runtimeDir, "*.dll"));
        startInfo.ArgumentList.Add("-r");
        startInfo.ArgumentList.Add(Path.Combine(assemblyDir, "*.dll"));

        using var process = Process.Start(startInfo)!;
        var stdout = process.StandardOutput.ReadToEnd();
        var stderr = process.StandardError.ReadToEnd();
        process.WaitForExit();

        // Collect the distinct error kinds (the [Kind] token after "Error"),
        // ignoring the assembly path so a temp-name difference is not a diff.
        var kinds = new HashSet<string>();
        foreach (Match match in Regex.Matches(stdout + "\n" + stderr, @"Error \[([^\]]+)\]"))
        {
            kinds.Add(match.Groups[1].Value);
        }

        return kinds;
    }

    // ------------------------------------------------------------------
    // Self-defined marker (engine weaving itself)
    // ------------------------------------------------------------------
    //
    // The engine assembly is woven at engine-build time. Unlike a game assembly,
    // the marker type lives IN the module being rewritten (Acacia.Engine defines
    // AcaciaWeavedAttribute), and there is no external Acacia.Engine reference to
    // resolve because the engine does not reference itself. These tests synthesize
    // an assembly named "Acacia.Engine" that defines the marker type itself — no
    // engine reference on the input path — and assert the self-defined weave path.

    /// Reference paths WITHOUT Acacia.Engine: the self-defined weave must resolve
    /// the marker from the module itself, proving no external engine reference is
    /// consulted. Only the framework directory is seeded (for incidental reads).
    private static IReadOnlyList<string> FrameworkOnlyReferencePaths => new[]
    {
        Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll"),
    };

    [Fact]
    public void Weave_self_defined_marker_injects_once_and_is_idempotent()
    {
        var dll = BuildSelfDefinedAssembly();

        Assert.Null(Weaver.Inspect(dll));

        var first = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);
        Assert.Equal(Weaver.Version, first.Version);
        Assert.Contains("marker", first.AppliedPasses);
        Assert.Equal(Weaver.Version, Weaver.Inspect(dll));

        // Re-weaving an already-woven self-defining assembly is a no-op.
        var second = Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);
        Assert.Equal(Weaver.Version, second.Version);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);

        // Exactly one marker, and its constructor's declaring type is defined in
        // THIS module (the self-defined path) — never imported from an external
        // Acacia.Engine reference, of which there is none.
        var markers = assembly.CustomAttributes
            .Where(a => a.AttributeType.FullName == MarkerPass.MarkerFullName)
            .ToList();
        Assert.Single(markers);
        var declaring = markers[0].Constructor.DeclaringType.Resolve();
        Assert.NotNull(declaring);
        Assert.Same(assembly.MainModule, declaring!.Module);
        Assert.DoesNotContain(
            assembly.MainModule.AssemblyReferences,
            reference => reference.Name == "Acacia.Engine");
    }

    [Fact]
    public void Weave_self_defined_marker_preserves_sequence_points()
    {
        var dll = BuildSelfDefinedAssembly();

        var before = ReadSymbolShape(dll);
        Assert.True(before.SequencePoints > 0, "self-defined fixture should ship sequence points");
        Assert.True(before.Documents > 0, "self-defined fixture should ship a source document");

        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));

        var after = ReadSymbolShape(dll);
        Assert.Equal(before.SequencePoints, after.SequencePoints);
        Assert.Equal(before.Documents, after.Documents);
    }

    [Fact]
    public void Weave_self_defined_marker_is_deterministic_across_runs()
    {
        // Weave a fresh copy of the same synthesized assembly at one fixed path
        // twice; the byte images must match (MVID preserved, no wall-clock stamp).
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-self-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "Acacia.Engine.dll");

        var first = WeaveFreshSelfDefinedAt(dll);
        var second = WeaveFreshSelfDefinedAt(dll);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) WeaveFreshSelfDefinedAt(string dll)
    {
        var pdb = Path.ChangeExtension(dll, ".pdb");
        File.Delete(dll);
        File.Delete(pdb);
        WriteSelfDefinedAssembly(dll);
        Weaver.Run(new WeaveOptions(dll, FrameworkOnlyReferencePaths));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    private static string BuildSelfDefinedAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-self-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "Acacia.Engine.dll");
        WriteSelfDefinedAssembly(dll);
        return dll;
    }

    /// Synthesize an assembly named "Acacia.Engine" that DEFINES
    /// Acacia.Engine.AcaciaWeavedAttribute itself (a single-int-arg attribute) and
    /// a method carrying sequence points, then write it with a portable PDB. This
    /// mirrors the real engine assembly's self-defined marker: the type lives in
    /// the module, and the module carries no Acacia.Engine reference. A fixed MVID
    /// and document path keep the write reproducible for the determinism test.
    private static void WriteSelfDefinedAssembly(string dll)
    {
        var name = new AssemblyNameDefinition("Acacia.Engine", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(name, "Acacia.Engine", ModuleKind.Dll);
        var module = assembly.MainModule;
        module.Mvid = new Guid("1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809");

        var attributeBase = module.ImportReference(typeof(Attribute));
        var attributeType = new TypeDefinition(
            "Acacia.Engine",
            "AcaciaWeavedAttribute",
            TypeAttributes.Public | TypeAttributes.Sealed,
            attributeBase);
        module.Types.Add(attributeType);

        var baseCtor = module.ImportReference(
            typeof(Attribute).GetConstructor(
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                binder: null,
                Type.EmptyTypes,
                modifiers: null));
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        ctor.Parameters.Add(new ParameterDefinition(
            "version", ParameterAttributes.None, module.TypeSystem.Int32));
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, baseCtor);
        ctorIl.Emit(OpCodes.Ret);
        attributeType.Methods.Add(ctor);

        // A type with a multi-statement method so the portable PDB has real
        // sequence points to compare before and after the weave.
        var workerType = new TypeDefinition(
            "Acacia.Engine.SelfWeave",
            "Worker",
            TypeAttributes.Public | TypeAttributes.Class,
            module.TypeSystem.Object);
        module.Types.Add(workerType);
        var method = new MethodDefinition("Add", MethodAttributes.Public, module.TypeSystem.Int32);
        method.Parameters.Add(new ParameterDefinition("a", ParameterAttributes.None, module.TypeSystem.Int32));
        method.Parameters.Add(new ParameterDefinition("b", ParameterAttributes.None, module.TypeSystem.Int32));
        var il = method.Body.GetILProcessor();
        var loadA = il.Create(OpCodes.Ldarg_1);
        var ret = il.Create(OpCodes.Ret);
        il.Append(loadA);
        il.Emit(OpCodes.Ldarg_2);
        il.Emit(OpCodes.Add);
        il.Append(ret);
        workerType.Methods.Add(method);

        var document = new Document("SelfWeave.cs")
        {
            Language = DocumentLanguage.CSharp,
            LanguageVendor = DocumentLanguageVendor.Microsoft,
            Type = DocumentType.Text,
        };
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(loadA, document) { StartLine = 10, StartColumn = 9, EndLine = 10, EndColumn = 25 });
        method.DebugInformation.SequencePoints.Add(
            new SequencePoint(ret, document) { StartLine = 11, StartColumn = 9, EndLine = 11, EndColumn = 18 });

        assembly.Write(dll, new WriterParameters
        {
            WriteSymbols = true,
            SymbolWriterProvider = new PortablePdbWriterProvider(),
        });
    }

    // ------------------------------------------------------------------
    // Import weave: synthesized facade + registration
    // ------------------------------------------------------------------
    //
    // The compiled TestFixtures.dll is the exact shape of a prebuilt vendor game
    // library: it references Acacia.Engine and contains concrete AcaciaScript
    // subclasses (ImportScriptFixtures.cs), but the source generator never ran
    // over it, so it has no AcaciaGeneratedModule facade and no registration. The
    // import weave must synthesize both.

    private const string PlayerFqn = "Acacia.Weaver.TestFixtures.ImportedPlayerController";
    private const string SpinnerFqn = "Acacia.Weaver.TestFixtures.ImportedSpinner";
    private const string RequiredComponentFqn = "Acacia.Weaver.TestFixtures.SampleRequiredComponent";

    private static ulong TypeIdOf(string fqn) =>
        XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fqn));

    private static string StageImportFixtureWithTypeAliases(
        string typeName,
        params string?[] aliases)
    {
        string dll = StageFixture();
        using var engine = AssemblyDefinition.ReadAssembly(ReferencePaths[0]);
        MethodDefinition attributeCtor = engine.MainModule
            .GetType("Acacia.Engine.RenamedFromAttribute")
            .Methods.Single(method => method.IsConstructor && method.Parameters.Count == 1);

        using var assembly = AssemblyDefinition.ReadAssembly(
            dll,
            new ReaderParameters
            {
                InMemory = true,
                ReadSymbols = true,
                SymbolReaderProvider = new DefaultSymbolReaderProvider(throwIfNoSymbol: false),
            });
        TypeDefinition script = assembly.MainModule.GetType(typeName);
        MethodReference importedCtor = assembly.MainModule.ImportReference(attributeCtor);
        foreach (string? alias in aliases)
        {
            var attribute = new CustomAttribute(importedCtor);
            attribute.ConstructorArguments.Add(
                new CustomAttributeArgument(assembly.MainModule.TypeSystem.String, alias));
            script.CustomAttributes.Add(attribute);
        }
        assembly.Write(
            dll,
            new WriterParameters { WriteSymbols = assembly.MainModule.HasSymbols });
        return dll;
    }

    [Fact]
    public void XxHash64_matches_reference_vectors()
    {
        // Pin the weaver's duplicated xxHash against the source generator's known
        // vectors; the facade namespace and typeIds depend on byte-for-byte parity.
        Assert.Equal(0xEF46DB3751D8E999UL, XxHash64.Hash(Array.Empty<byte>()));
        Assert.Equal(0xD24EC4F1A98C6E5BUL, XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes("a")));
    }

    [Theory]
    [InlineData("TestFixtures")]
    [InlineData("GameAssembly")]
    [InlineData("Vendor.Physics")]
    [InlineData("123-weird.name")]
    [InlineData("")]
    public void Import_facade_namespace_matches_generator_formula(string name)
    {
        // Independent reproduction of BehaviourRegistrationGenerator.ModuleFacadeNamespace
        // / SanitizeNamespaceSegment. The weaver's helper must land in the exact
        // namespace the entry generator scans for.
        string effective = string.IsNullOrEmpty(name) ? "GameAssembly" : name;
        var sanitized = new System.Text.StringBuilder(effective.Length);
        foreach (char c in effective)
        {
            sanitized.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
        }
        if (sanitized.Length == 0 || char.IsDigit(sanitized[0]))
        {
            sanitized.Insert(0, '_');
        }
        ulong hash = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(effective));
        string suffix = ((uint)hash).ToString("x8", System.Globalization.CultureInfo.InvariantCulture);
        string expected = $"Acacia.Generated.Modules.{sanitized}_{suffix}";

        Assert.Equal(expected, ImportFacadeNaming.Namespace(name));
    }

    [Fact]
    public void Import_synthesizes_public_facade_in_generator_namespace()
    {
        var dll = StageFixture();

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        Assert.Equal(WeaveOutcome.Woven, result.Outcome);
        Assert.Contains("import-facade", result.AppliedPasses);
        Assert.Contains("marker", result.AppliedPasses);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.SingleOrDefault(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);
        Assert.NotNull(facade);
        Assert.True(facade!.IsPublic, "facade must be public for the entry generator to see it");
        Assert.True(facade.IsAbstract && facade.IsSealed, "facade must be a static class");

        foreach (var method in new[]
        {
            "RegisterScriptsForNativeHost", "RegisterScriptFactoriesManagedOnly",
            "RegisterData", "RegisterSerializers",
        })
        {
            var m = facade.Methods.SingleOrDefault(x => x.Name == method);
            Assert.True(m is { IsPublic: true, IsStatic: true }, $"missing public static {method}");
        }
    }

    [Fact]
    public void Import_registers_scripts_with_expected_scriptruntime_calls()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);

        var nativeHost = facade.Methods.Single(m => m.Name == "RegisterScriptsForNativeHost").Body.Instructions;
        var managedOnly = facade.Methods.Single(m => m.Name == "RegisterScriptFactoriesManagedOnly").Body.Instructions;

        // Two concrete scripts (ImportedPlayerController, ImportedSpinner); the
        // abstract ImportedScriptBase is excluded, and SampleFixture is not a script.
        Assert.Equal(2, CountCalls(nativeHost, "RegisterScript"));
        Assert.Equal(2, CountCalls(nativeHost, "RegisterManagedScriptFactory"));
        // RegisterScriptsForNativeHost == RegisterAll: it runs the factory loop too.
        Assert.Equal(2, CountCalls(managedOnly, "RegisterManagedScriptFactory"));
        Assert.Equal(0, CountCalls(managedOnly, "RegisterScript"));

        // Attribute-derived registration for ImportedPlayerController:
        // [ExecutionOrder(42)], [DisallowMultipleComponent], [RequireComponent(...)].
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptExecutionOrder"));
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptDisallowMultiple"));
        Assert.Equal(1, CountCalls(nativeHost, "SetScriptRequiredComponents"));

        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(PlayerFqn))), "player typeId literal missing");
        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(SpinnerFqn))), "spinner typeId literal missing");
        Assert.True(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(RequiredComponentFqn))), "required-component typeId literal missing");
        Assert.True(HasLdcI4(nativeHost, 42), "execution-order literal 42 missing");

        // The runtime name argument is the fully-qualified type name.
        Assert.Contains(nativeHost, i => i.OpCode == OpCodes.Ldstr && (string)i.Operand == PlayerFqn);
    }

    [Fact]
    public void Import_registers_type_aliases_as_managed_factory_names_with_canonical_id()
    {
        const string alphaAlias = "Legacy.Game.AlphaController";
        const string zedAlias = "Legacy.Game.ZedController";
        string dll = StageImportFixtureWithTypeAliases(PlayerFqn, zedAlias, alphaAlias);

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition facade = assembly.MainModule.Types.Single(
            type => type.Name == ImportFacadeNaming.TypeName);
        IList<Instruction> nativeHost = facade.Methods
            .Single(method => method.Name == "RegisterScriptsForNativeHost")
            .Body.Instructions;
        IList<Instruction> managedOnly = facade.Methods
            .Single(method => method.Name == "RegisterScriptFactoriesManagedOnly")
            .Body.Instructions;

        Assert.Equal(4, CountCalls(nativeHost, "RegisterManagedScriptFactory"));
        Assert.Equal(4, CountCalls(managedOnly, "RegisterManagedScriptFactory"));
        Assert.Equal(2, CountCalls(nativeHost, "RegisterScript"));

        int alphaNameIndex = managedOnly.ToList().FindIndex(
            instruction => instruction.OpCode == OpCodes.Ldstr &&
                string.Equals(instruction.Operand as string, alphaAlias, StringComparison.Ordinal));
        int zedNameIndex = managedOnly.ToList().FindIndex(
            instruction => instruction.OpCode == OpCodes.Ldstr &&
                string.Equals(instruction.Operand as string, zedAlias, StringComparison.Ordinal));
        Assert.True(alphaNameIndex >= 1);
        Assert.True(zedNameIndex > alphaNameIndex, "aliases must be emitted in ordinal order");

        foreach (int nameIndex in new[] { alphaNameIndex, zedNameIndex })
        {
            Assert.Equal(OpCodes.Ldc_I8, managedOnly[nameIndex - 1].OpCode);
            Assert.Equal(
                unchecked((long)TypeIdOf(PlayerFqn)),
                Assert.IsType<long>(managedOnly[nameIndex - 1].Operand));
            Instruction call = managedOnly
                .Skip(nameIndex + 1)
                .First(instruction => instruction.OpCode == OpCodes.Call);
            MethodReference target = Assert.IsAssignableFrom<MethodReference>(call.Operand);
            Assert.Equal("RegisterManagedScriptFactory", target.Name);
            Assert.IsNotType<GenericInstanceMethod>(target);
        }

        string[] nativeRegistrationNames = nativeHost
            .Select((instruction, index) => (instruction, index))
            .Where(pair => pair.instruction.OpCode == OpCodes.Call &&
                pair.instruction.Operand is MethodReference method &&
                method.Name == "RegisterScript")
            .Select(pair => Assert.IsType<string>(nativeHost[pair.index - 2].Operand))
            .ToArray();
        Assert.Equal(new[] { PlayerFqn, SpinnerFqn }, nativeRegistrationNames);
        Assert.False(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(alphaAlias))));
        Assert.False(HasLdcI8(nativeHost, unchecked((long)TypeIdOf(zedAlias))));
    }

    [Theory]
    [InlineData("", "must not be empty")]
    [InlineData(" Legacy.Game.Player", "surrounded by whitespace")]
    [InlineData("global::Legacy.Game.Player", "not a prior fully-qualified")]
    [InlineData("Legacy..Player", "not a prior fully-qualified")]
    public void Import_rejects_invalid_type_aliases(string alias, string expectedReason)
    {
        string dll = StageImportFixtureWithTypeAliases(PlayerFqn, alias);

        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true)));

        Assert.Contains("ACACIA011", error.Message);
        Assert.Contains(PlayerFqn, error.Message);
        Assert.Contains(expectedReason, error.Message);
    }

    [Fact]
    public void Import_rejects_current_or_duplicate_type_aliases()
    {
        string currentName = StageImportFixtureWithTypeAliases(PlayerFqn, PlayerFqn);
        WeaverException currentError = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(currentName, ReferencePaths, Import: true)));
        Assert.Contains("is already the current name", currentError.Message);

        const string alias = "Legacy.Game.PlayerController";
        string duplicate = StageImportFixtureWithTypeAliases(PlayerFqn, alias, alias);
        WeaverException duplicateError = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(duplicate, ReferencePaths, Import: true)));
        Assert.Contains("is declared more than once", duplicateError.Message);
    }

    [Fact]
    public void Import_data_and_serializer_facade_methods_are_documented_noops()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        var expectedNs = ImportFacadeNaming.Namespace("TestFixtures");
        var facade = assembly.MainModule.Types.Single(
            t => t.Name == ImportFacadeNaming.TypeName && t.Namespace == expectedNs);

        foreach (var name in new[] { "RegisterData", "RegisterSerializers" })
        {
            var body = facade.Methods.Single(m => m.Name == name).Body.Instructions;
            Assert.Single(body);
            Assert.Equal(OpCodes.Ret, body[0].OpCode);
        }
    }

    [Fact]
    public void Import_is_idempotent_no_duplicate_facade()
    {
        var dll = StageFixture();

        var first = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.Woven, first.Outcome);

        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        Assert.Equal(WeaveOutcome.AlreadyWoven, second.Outcome);

        using var assembly = AssemblyDefinition.ReadAssembly(dll);
        Assert.Equal(1, assembly.MainModule.Types.Count(t => t.Name == ImportFacadeNaming.TypeName));
    }

    [Fact]
    public void Import_facade_pass_declines_when_facade_already_present()
    {
        var dll = StageFixture();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));

        // Re-open the woven module and apply the pass directly, bypassing the
        // marker idempotency guard: it must decline because a facade exists.
        var directory = Path.GetDirectoryName(dll)!;
        using var resolver = new WeaverAssemblyResolver(directory, ReferencePaths);
        var readerParameters = new ReaderParameters { InMemory = true, AssemblyResolver = resolver };
        using var assembly = AssemblyDefinition.ReadAssembly(dll, readerParameters);
        var context = new WeaveContext(assembly.MainModule, Weaver.Version);

        Assert.False(new ImportFacadePass().Apply(context));
    }

    [Fact]
    public void Import_weave_is_deterministic_across_runs()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-import-det-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "TestFixtures.dll");
        var pdb = Path.Combine(dir, "TestFixtures.pdb");

        var first = ImportWeaveFreshCopyAt(dll, pdb);
        var second = ImportWeaveFreshCopyAt(dll, pdb);

        Assert.Equal(first.Dll, second.Dll);
        Assert.Equal(first.Pdb, second.Pdb);
    }

    private static (byte[] Dll, byte[]? Pdb) ImportWeaveFreshCopyAt(string dll, string pdb)
    {
        File.Delete(dll);
        File.Delete(pdb);
        File.Copy(FixtureDll, dll);
        if (File.Exists(FixturePdb))
        {
            File.Copy(FixturePdb, pdb);
        }

        Weaver.Run(new WeaveOptions(dll, ReferencePaths, Import: true));
        var dllBytes = File.ReadAllBytes(dll);
        var pdbBytes = File.Exists(pdb) ? File.ReadAllBytes(pdb) : null;
        return (dllBytes, pdbBytes);
    }

    [Fact]
    public void Import_woven_assembly_introduces_no_new_ilverify_errors()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping import ILVerify gate.");
            return;
        }

        var unwoven = StageFixture();
        var woven = StageFixture();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths, Import: true));

        var baseline = RunIlVerify(ilverify, unwoven);
        var wovenErrors = RunIlVerify(ilverify, woven);

        var introduced = wovenErrors.Except(baseline).ToList();
        Assert.True(
            introduced.Count == 0,
            "import weave introduced new ILVerify error kinds: " + string.Join(", ", introduced));
    }

    // ------------------------------------------------------------------
    // Import batch: content-addressed cache + retarget plan
    // ------------------------------------------------------------------

    [Fact]
    public void Import_batch_weaves_copy_and_writes_plan_leaving_original_untouched()
    {
        var staged = StageFixture();
        Assert.Null(Weaver.Inspect(staged));

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-cache-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut));

        var originals = NonEmptyLines(originalsOut);
        var wovens = NonEmptyLines(wovensOut);
        Assert.Single(originals);
        Assert.Single(wovens);
        Assert.Equal(Path.GetFullPath(staged), originals[0]);

        // The woven copy lives under the cache, is woven, and carries the facade.
        Assert.StartsWith(Path.GetFullPath(cacheDir), wovens[0]);
        Assert.NotNull(Weaver.Inspect(wovens[0]));
        using (var asm = AssemblyDefinition.ReadAssembly(wovens[0]))
        {
            Assert.Contains(asm.MainModule.Types, t => t.Name == ImportFacadeNaming.TypeName);
        }

        // The original is never mutated.
        Assert.Null(Weaver.Inspect(staged));

        // A second run is a cache hit and writes the identical plan.
        ImportBatch.Run(new ImportBatchOptions(new[] { staged }, ReferencePaths, cacheDir, originalsOut, wovensOut));
        Assert.Equal(wovens, NonEmptyLines(wovensOut));
    }

    [Fact]
    public void Import_batch_skips_the_engine_and_non_game_references()
    {
        var engineDll = Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll");
        var coreLib = Path.Combine(RuntimeEnvironment.GetRuntimeDirectory(), "System.Private.CoreLib.dll");

        var cacheDir = Path.Combine(Path.GetTempPath(), "acacia-import-skip-" + Guid.NewGuid().ToString("N"));
        var originalsOut = Path.Combine(cacheDir, "originals.txt");
        var wovensOut = Path.Combine(cacheDir, "wovens.txt");

        ImportBatch.Run(new ImportBatchOptions(
            new[] { engineDll, coreLib }, ReferencePaths, cacheDir, originalsOut, wovensOut));

        Assert.Empty(NonEmptyLines(originalsOut));
        Assert.Empty(NonEmptyLines(wovensOut));
    }

    // ------------------------------------------------------------------
    // Tier-1 field weave: blob-backed property rewrite
    // ------------------------------------------------------------------
    //
    // TestFixtures.dll never ran the source generator, so it carries no
    // Acacia.Generated.EcsFieldManifest and the field-weave pass no-ops on it.
    // These tests synthesize the exact post-generator shape instead: a game
    // assembly referencing the real engine, one AcaciaScript subclass with a
    // Tier-1 float field (constructor initializer plus read and write sites),
    // and the baked manifest naming that field.

    private const string MoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedMover";

    [Fact]
    public void Tier1_weave_preserves_zero_field_manifest_entry_for_scanner()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false);
        var fieldlessManifest =
            "{\"schemaVersion\":5,\"referenceTypes\":[],\"types\":[{\"fullName\":\"" + MoverFqn +
            "\",\"typeId\":1,\"typeAliases\":[],\"fixedFields\":[]," +
            "\"dynamicFields\":[],\"aggregateFields\":[]}]}";
        ReplaceManifestJsonRaw(dll, fieldlessManifest);

        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var manifest = woven.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        var json = manifest.Fields.Single(field => field.Name == "Json" && field.IsLiteral);
        Assert.Equal(fieldlessManifest, json.Constant);
    }

    [Fact]
    public void Tier1_weave_rewrites_field_to_blob_property_and_strips_ctor_store()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MoverFqn);

        // The field is gone; a property with the field's exact name replaced it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Speed");
        var property = Assert.Single(type.Properties, p => p.Name == "Speed");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        // Accessor IL shape: fetch the blob span, index the baked offset, and
        // read/write unaligned through it.
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteUnaligned"));

        // The constructor's field-initializer store was discarded: the blob is
        // authoritative and is not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Speed"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Speed"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Speed"));

        // The per-type woven-field table records name:offset:size:tag.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Speed:0:4:0", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier1_weave_supports_sbyte_ushort_and_char_value_tags()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withExtendedValueTags: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MoverFqn);
        foreach (var name in new[] { "Bias", "Capacity", "Marker" })
        {
            Assert.DoesNotContain(type.Fields, field => field.Name == name);
            var property = Assert.Single(type.Properties, property => property.Name == name);
            Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
            Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteUnaligned"));
        }

        var attribute = Assert.Single(
            type.CustomAttributes,
            candidate => candidate.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal(
            "Speed:0:4:0;Bias:4:1:14;Capacity:6:2:15;Marker:8:2:16",
            (string)attribute.ConstructorArguments[0].Value);
    }

    [Theory]
    [InlineData(1, 4, 4, "compiled type 'System.Single' maps to tag 0")]
    [InlineData(0, 8, 4, "size/align 8/4")]
    [InlineData(0, 4, 8, "size/align 4/8")]
    public void Tier1_manifest_rejects_fixed_type_and_layout_skew(
        byte tag,
        int size,
        int align,
        string expected)
    {
        var dll = BuildTier1FixtureAssembly(
            withLdflda: false,
            speedTag: tag,
            speedSize: size,
            speedAlign: align);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Tier1_woven_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier1FixtureAssembly(withLdflda: false);
        var woven = BuildTier1FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // Unlike the engine (which carries hand-written unsafe/FFI code), the
        // synthesized fixture is fully verifiable IL, so both sides must be
        // completely clean — the woven accessors (span local, indexer,
        // Unsafe.Read/WriteUnaligned) and the ctor's discarded initializer
        // included.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_ldflda_of_woven_field()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_weaves_value_field_leaf_reads_and_rmw_with_leaf_merge()
    {
        var dll = BuildTier46ScalarAddressFixture(ScalarAddressFlaw.None);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AddressScript");
        Assert.DoesNotContain(type.Fields, field => field.Name == "Position");

        var set = type.Methods.Single(method => method.Name == "SetX");
        Assert.Equal(2, CountCalls(set.Body.Instructions, "get_Position"));
        Assert.Equal(1, CountCalls(set.Body.Instructions, "set_Position"));
        Assert.DoesNotContain(set.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldflda &&
            instruction.Operand is FieldReference field && field.Name == "Position");

        var compound = type.Methods.Single(method => method.Name == "AddY");
        Assert.Equal(2, CountCalls(compound.Body.Instructions, "get_Position"));
        Assert.Equal(1, CountCalls(compound.Body.Instructions, "set_Position"));

        var read = type.Methods.Single(method => method.Name == "ReadZ");
        Assert.Equal(1, CountCalls(read.Body.Instructions, "get_Position"));
        Assert.Equal(0, CountCalls(read.Body.Instructions, "set_Position"));

        var format = type.Methods.Single(method => method.Name == "Format");
        Assert.Equal(1, CountCalls(format.Body.Instructions, "get_Position"));
        Assert.Equal(0, CountCalls(format.Body.Instructions, "set_Position"));
    }

    [Theory]
    [InlineData(ScalarAddressFlaw.RefLocal, "byref local")]
    [InlineData(ScalarAddressFlaw.RefReturn, "returned by reference")]
    [InlineData(ScalarAddressFlaw.RefCall, "ref/out/in parameter")]
    [InlineData(ScalarAddressFlaw.Interlocked, "atomic operation")]
    [InlineData(ScalarAddressFlaw.Branch, "control flow")]
    [InlineData(ScalarAddressFlaw.MultiAliasWrite, "alias remains live")]
    [InlineData(ScalarAddressFlaw.GenericOverload, "mutable instance call")]
    public void Tier46_rejects_value_field_address_escapes(
        ScalarAddressFlaw flaw, string expected)
    {
        var dll = BuildTier46ScalarAddressFixture(flaw);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, ex.Message);
        Assert.Contains("AddressScript.Position", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_scalar_address_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var woven = BuildTier46ScalarAddressFixture(ScalarAddressFlaw.None);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_constructor_body_write()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withConstructorBodyWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("constructor writes a woven serialized field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_errors_loudly_on_constructor_called_helper_write()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withConstructorHelperWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("before native field storage is attached", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rewrites_foreign_constructor_store_instead_of_dropping_it()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withForeignConstructorWrite: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var writer = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.ForeignWriter");
        var ctor = writer.Methods.Single(method => method.IsConstructor && !method.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(ctor.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rewrites_cross_instance_store_in_same_type_constructor()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withCrossInstanceConstructorWrite: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var mover = woven.MainModule.GetType(MoverFqn);
        var ctor = mover.Methods.Single(method => method.IsConstructor && method.Parameters.Count == 1);
        Assert.DoesNotContain(ctor.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(ctor.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rejects_store_in_same_type_delegating_constructor()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withDelegatingConstructorWrite: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("constructor writes a woven serialized field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rejects_derived_constructor_access_to_inherited_woven_field()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withDerivedConstructorAccess: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("inherited woven field", ex.Message);
        Assert.Contains(MoverFqn + ".Speed", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier1_weave_rejects_constructor_this_alias_and_static_helper_write()
    {
        foreach (var dll in new[]
                 {
                     BuildTier1FixtureAssembly(withLdflda: false, withSelfAliasWrite: true),
                     BuildTier1FixtureAssembly(withLdflda: false, withStaticHelperWrite: true),
                 })
        {
            var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains(MoverFqn + ".Speed", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier1_weave_allows_constructor_call_on_known_other_instance()
    {
        var dll = BuildTier1FixtureAssembly(withLdflda: false, withOtherHelperCall: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var mover = woven.MainModule.GetType(MoverFqn);
        var helper = mover.Methods.Single(method => method.Name == "InitializeOther");
        Assert.Equal(1, CountCalls(helper.Body.Instructions, "set_Speed"));
    }

    [Fact]
    public void Tier1_weave_rejects_constructor_this_flow_through_all_helper_shapes()
    {
        foreach (var dll in new[]
                 {
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withOtherThenThisHelperCalls: true),
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withExternalStaticHelperWrite: true),
                     BuildTier1FixtureAssembly(
                         withLdflda: false,
                         withInterfaceDispatch: true),
                 })
        {
            var ex = Assert.Throws<WeaverException>(
                () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains("before native field storage is attached", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier1_weave_rejects_immediate_delegate_but_preserves_deferred_delegate()
    {
        var immediate = BuildTier1FixtureAssembly(withLdflda: false, withImmediateDelegate: true);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(immediate, ReferencePaths)));
        Assert.Contains("before native field storage is attached", ex.Message);

        var deferred = BuildTier1FixtureAssembly(withLdflda: false, withDeferredDelegate: true);
        Weaver.Run(new WeaveOptions(deferred, ReferencePaths));
        using var woven = AssemblyDefinition.ReadAssembly(deferred);
        var mover = woven.MainModule.GetType(MoverFqn);
        var callback = mover.Methods.Single(method => method.Name.Contains("b__", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(callback.Body.Instructions, "set_Speed"));
    }

    // ------------------------------------------------------------------
    // Tier-2 reference weave: asset / node / component GUID-slot properties
    // ------------------------------------------------------------------

    private const string RefMoverFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefMover";

    [Fact]
    public void Tier2_weave_rewrites_reference_fields_to_blob_properties()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefMoverFqn);

        // Each reference field was removed and replaced by a same-named property.
        foreach (var fieldName in new[] { "AssetField", "NodeField", "CameraField" })
        {
            Assert.DoesNotContain(type.Fields, f => f.Name == fieldName);
            var property = Assert.Single(type.Properties, p => p.Name == fieldName);
            Assert.NotNull(property.GetMethod);
            Assert.NotNull(property.SetMethod);
        }

        // Each accessor routes through the matching typed reference helper — asset
        // through AssetRef, node through World.TryGetNode, component through TryGet —
        // and never through the value-field Unsafe.Read/WriteUnaligned path.
        var asset = type.Properties.Single(p => p.Name == "AssetField");
        Assert.Equal(1, CountCalls(asset.GetMethod.Body.Instructions, "ReadAssetRefField"));
        Assert.Equal(1, CountCalls(asset.SetMethod.Body.Instructions, "WriteAssetRefField"));

        var node = type.Properties.Single(p => p.Name == "NodeField");
        Assert.Equal(1, CountCalls(node.GetMethod.Body.Instructions, "ReadNodeRefField"));
        Assert.Equal(1, CountCalls(node.SetMethod.Body.Instructions, "WriteNodeRefField"));

        var camera = type.Properties.Single(p => p.Name == "CameraField");
        Assert.Equal(1, CountCalls(camera.GetMethod.Body.Instructions, "ReadComponentRefField"));
        Assert.Equal(1, CountCalls(camera.SetMethod.Body.Instructions, "WriteComponentRefField"));

        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Equal(0, CountCalls(node.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));

        // The constructor's reference field-initializer store was discarded like any
        // woven field: the blob is authoritative and not attached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);

        // The per-type woven table records name:offset:size:tag for all three, in
        // offset order, with the 16-byte GUID-slot size and the ref tags (17/18).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal(
            "AssetField:0:16:17;NodeField:16:16:18;CameraField:32:16:18",
            (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier2_woven_reference_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier2FixtureAssembly(withLdflda: false);
        var woven = BuildTier2FixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized reference accessors (typed helper calls, upcast component
        // arguments, generic asset instantiation) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier2_weave_errors_loudly_on_ldflda_of_reference_field()
    {
        var dll = BuildTier2FixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(RefMoverFqn + ".NodeField", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-3 dynamic string weave: variable-size, native-storage-backed
    // properties driven by a version-stamped read cache
    // ------------------------------------------------------------------

    private const string GreeterFqn = "Acacia.Weaver.TestFixtures.SynthesizedGreeter";

    [Fact]
    public void Tier3_weave_rewrites_string_field_to_cached_native_property()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(GreeterFqn);

        // The string field is gone; a same-named readable/writable property took it.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Message");
        var property = Assert.Single(type.Properties, p => p.Name == "Message");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        // The weaver added exactly one private read-cache field, of the engine's
        // ScriptStringFieldCache type, to back the property.
        var cacheField = Assert.Single(
            type.Fields, f => f.FieldType.FullName == "Acacia.Engine.ScriptStringFieldCache");
        Assert.False(cacheField.IsPublic, "the read cache is a private implementation field");

        // The accessors route through the string helpers (not the blob span or the
        // Unsafe.Read/Write value path), threading the cache field by reference.
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, "ReadStringField"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "WriteStringField"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "GetScriptFieldBlobSpan"));
        Assert.Equal(0, CountCalls(property.GetMethod.Body.Instructions, "ReadUnaligned"));
        Assert.Contains(
            property.GetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);
        Assert.Contains(
            property.SetMethod.Body.Instructions,
            i => i.OpCode == OpCodes.Ldflda && i.Operand == cacheField);

        // The constructor's string initializer store was discarded like any woven
        // field: native DynamicScriptFields is authoritative and is not attached
        // during construction, so a woven string has no managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(0, CountCalls(ctor.Body.Instructions, "set_Message"));

        // Every remaining field access site was rewritten to the accessors.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(
            tick.Body.Instructions,
            i => i.OpCode == OpCodes.Ldfld || i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "get_Message"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "set_Message"));

        // A dynamic string has no fixed blob width, so its woven-table record is
        // name:0:0:13 (offset 0, size 0, dynamic-string tag 13).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Message:0:0:13", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier3_woven_string_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier3StringFixtureAssembly(withLdflda: false);
        var woven = BuildTier3StringFixtureAssembly(withLdflda: false);
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The synthesized string accessors (a managed-ref ldflda to the cache field
        // threaded into the helper calls) must be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier3_weave_errors_loudly_on_ldflda_of_string_field()
    {
        var dll = BuildTier3StringFixtureAssembly(withLdflda: true);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(GreeterFqn + ".Message", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    // ------------------------------------------------------------------
    // Tier-4 dynamic array weave: element loads/stores and length reads
    // rewritten in place to native array accessors (no managed array)
    // ------------------------------------------------------------------

    private const string ArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedArrayScript";

    [Fact]
    public void Tier4_weave_rewrites_value_array_field_to_native_forwarders()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        // The array field is gone and, unlike a scalar/reference/string field, no
        // same-named property replaced it: element access is fused in place to
        // per-field forwarders instead.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Numbers");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Numbers");

        // The four forwarders the fused call sites target.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySet");
        var length = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArrayLen");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Numbers>k__ArraySetAll");

        // Each forwarder routes through the matching AcaciaScript array helper -- the
        // fixed-width value-element helpers, not the string-element helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementValue"));
        Assert.Equal(1, CountCalls(length.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));

        // The read/write/length sites in Tick were fused to forwarder calls: no
        // managed array materialization (ldfld) and no ldelem/stelem/ldlen survive.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_I4 || i.OpCode == OpCodes.Stelem_I4 || i.OpCode == OpCodes.Ldlen);
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.Equal(1, CountCalls(tick.Body.Instructions, "<Numbers>k__ArrayLen"));

        // A whole-array assignment in a non-constructor method (`Numbers = new int[n]`)
        // becomes a SetAll forwarder call, not a stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Numbers>k__ArraySetAll"));

        // The constructor's field-initializer store was discarded: native storage is
        // authoritative and unattached during construction, so the array has no
        // managed default.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic array has no fixed blob slot, so its woven-table record is
        // name:0:0:19 (offset 0, size 0, dynamic-array tag 19).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Numbers:0:0:240", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_array_field_through_string_helpers()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        var getter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArrayGet");
        var setter = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySet");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ArraySetAll");

        // String elements are variable-width, so the forwarders route through the
        // string element helpers (two-call get, length-prefixed set/whole-array set),
        // never the fixed-width value helpers.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "ReadArrayElementString"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "WriteArrayElementString"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteArrayStringValue"));
        Assert.Equal(0, CountCalls(getter.Body.Instructions, "ReadArrayElementValue"));

        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Names:0:0:240", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_woven_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            var woven = BuildTier4ArrayFixtureAssembly(withLdelema: false, stringElement: stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The fused element accessors (forwarder calls threading the field name and
            // element tag into the generic/string helpers) and the ctor's discarded
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldelema_of_array_element()
    {
        var dll = BuildTier4ArrayFixtureAssembly(withLdelema: true, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldelema", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);

        // A loud error must not leave a half-woven assembly behind.
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_weaves_array_element_compound_rmw_through_get_and_set()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);
        var increment = type.Methods.Single(method => method.Name == "IncrementElement");
        Assert.Equal(1, CountCalls(increment.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(1, CountCalls(increment.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.DoesNotContain(increment.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldelema);
    }

    [Fact]
    public void Tier46_weaves_readonly_prefixed_array_address_without_orphaning_prefix()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withReadonlyElementRead: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ArrayScriptFqn);
        var read = type.Methods.Single(method => method.Name == "ReadElementByAddress");
        Assert.Equal(1, CountCalls(read.Body.Instructions, "<Numbers>k__ArrayGet"));
        Assert.Equal(0, CountCalls(read.Body.Instructions, "<Numbers>k__ArraySet"));
        Assert.DoesNotContain(read.Body.Instructions, instruction =>
            instruction.OpCode is { Code: Code.Readonly or Code.Ldelema });
    }

    [Fact]
    public void Tier46_rejects_no_check_prefix_on_array_address()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withNoCheckAddress: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("no-check prefix", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_rejects_array_replacement_during_index_evaluation()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withIdentityReplacement: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("may replace array field", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_rejects_unproven_external_call_during_array_capture()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withUnprovenExternalCall: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unproven external call", ex.Message);
        Assert.Contains(ArrayScriptFqn + ".Numbers", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_rejects_uninspectable_same_module_call_during_array_capture()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false,
            stringElement: false,
            withElementRmw: true,
            withUninspectableSameModuleCall: true);

        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("may replace array field", ex.Message);
        Assert.Contains("BodylessIndex", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_array_address_fixtures_are_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var dll in new[]
                 {
                     BuildTier4ArrayFixtureAssembly(
                         withLdelema: false,
                         stringElement: false,
                         withElementRmw: true),
                     BuildTier4ArrayFixtureAssembly(
                         withLdelema: false,
                         stringElement: false,
                         withReadonlyElementRead: true),
                 })
        {
            Weaver.Run(new WeaveOptions(dll, ReferencePaths));
            Assert.Empty(RunIlVerify(ilverify, dll));
        }
    }

    [Fact]
    public void Tier4_array_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false, stringElement: false, manifestElementTag: 23);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", ex.Message);
    }

    [Fact]
    public void Tier4_array_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier4ArrayFixtureAssembly(
            withLdelema: false, stringElement: false, manifestElementTag: 13);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", ex.Message);
        Assert.Contains("maps to tag 1", ex.Message);
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// single-dimension array field (an <c>int[]</c> with tag-1 value elements, or a
    /// <c>string[]</c> with tag-13 string elements), a constructor initializer, a
    /// read/write/length site, and a whole-array reassignment, plus the baked manifest
    /// naming it under <c>dynamicFields</c> as a dynamic array (kind 1). With
    /// <paramref name="withLdelema"/> a method discards an escaped element address,
    /// which remains a loud error; bounded address reads and writes use the other
    /// fixture switches.
    private static string BuildTier4ArrayFixtureAssembly(
        bool withLdelema,
        bool stringElement,
        byte? manifestElementTag = null,
        bool withElementRmw = false,
        bool withReadonlyElementRead = false,
        bool withNoCheckAddress = false,
        bool withIdentityReplacement = false,
        bool withUnprovenExternalCall = false,
        bool withUninspectableSameModuleCall = false)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        TypeReference elementType = stringElement ? module.TypeSystem.String : module.TypeSystem.Int32;
        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Numbers";
        var arrayType = new ArrayType(elementType);
        OpCode ldelem = stringElement ? OpCodes.Ldelem_Ref : OpCodes.Ldelem_I4;
        OpCode stelem = stringElement ? OpCodes.Stelem_Ref : OpCodes.Stelem_I4;

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, arrayType);
        script.Fields.Add(field);

        // Constructor with an array field initializer (`public T[] Field = new T[3];`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_I4_3);
        ctorIl.Emit(OpCodes.Newarr, elementType);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Read one element, write one element, read the length.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        // element read: `_ = Field[0];`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_0);
        tickIl.Emit(ldelem);
        tickIl.Emit(OpCodes.Pop);
        // element write: `Field[1] = <value>;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldc_I4_1);
        if (stringElement)
        {
            tickIl.Emit(OpCodes.Ldstr, "x");
        }
        else
        {
            tickIl.Emit(OpCodes.Ldc_I4_7);
        }
        tickIl.Emit(stelem);
        // length read: `_ = Field.Length;`
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, field);
        tickIl.Emit(OpCodes.Ldlen);
        tickIl.Emit(OpCodes.Conv_I4);
        tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Whole-array reassignment in a non-constructor: `Field = new T[2];`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0);
        replaceIl.Emit(OpCodes.Ldc_I4_2);
        replaceIl.Emit(OpCodes.Newarr, elementType);
        replaceIl.Emit(OpCodes.Stfld, field);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        if (withLdelema)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldfld, field);
            grabIl.Emit(OpCodes.Ldc_I4_0);
            grabIl.Emit(OpCodes.Ldelema, elementType);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            script.Methods.Add(grab);
        }

        if (withElementRmw)
        {
            if (stringElement)
            {
                throw new ArgumentException("element RMW fixture requires a value element");
            }

            MethodDefinition? replaceAndGetIndex = null;
            if (withIdentityReplacement)
            {
                replaceAndGetIndex = new MethodDefinition(
                    "ReplaceAndGetIndex", MethodAttributes.Private,
                    module.TypeSystem.Int32);
                var replaceIndexIl = replaceAndGetIndex.Body.GetILProcessor();
                replaceIndexIl.Emit(OpCodes.Ldarg_0);
                replaceIndexIl.Emit(OpCodes.Ldc_I4_1);
                replaceIndexIl.Emit(OpCodes.Newarr, elementType);
                replaceIndexIl.Emit(OpCodes.Stfld, field);
                replaceIndexIl.Emit(OpCodes.Ldc_I4_0);
                replaceIndexIl.Emit(OpCodes.Ret);
                script.Methods.Add(replaceAndGetIndex);
            }

            MethodDefinition? bodylessIndex = null;
            if (withUninspectableSameModuleCall)
            {
                bodylessIndex = new MethodDefinition(
                    "BodylessIndex",
                    MethodAttributes.Private | MethodAttributes.Static |
                    MethodAttributes.PInvokeImpl,
                    module.TypeSystem.Int32);
                script.Methods.Add(bodylessIndex);
            }

            // Compiler-real `Numbers[0] += 1`: ldelema produces the bounded
            // element address, dup keeps it for the final stind, and the read
            // drives the arithmetic value.
            var increment = new MethodDefinition(
                "IncrementElement", MethodAttributes.Public, module.TypeSystem.Void);
            var incrementIl = increment.Body.GetILProcessor();
            incrementIl.Emit(OpCodes.Ldarg_0);
            incrementIl.Emit(OpCodes.Ldfld, field);
            if (withUnprovenExternalCall)
            {
                var keepAlive = module.ImportReference(
                    typeof(GC).GetMethod(nameof(GC.KeepAlive), new[] { typeof(object) }));
                incrementIl.Emit(OpCodes.Ldarg_0);
                incrementIl.Emit(OpCodes.Call, keepAlive);
            }
            if (bodylessIndex is not null)
            {
                incrementIl.Emit(OpCodes.Call, bodylessIndex);
            }
            else if (replaceAndGetIndex is null)
            {
                incrementIl.Emit(OpCodes.Ldc_I4_0);
            }
            else
            {
                incrementIl.Emit(OpCodes.Ldarg_0);
                incrementIl.Emit(OpCodes.Call, replaceAndGetIndex);
            }
            incrementIl.Emit(OpCodes.Ldelema, elementType);
            incrementIl.Emit(OpCodes.Dup);
            incrementIl.Emit(OpCodes.Ldind_I4);
            incrementIl.Emit(OpCodes.Ldc_I4_1);
            incrementIl.Emit(OpCodes.Add);
            incrementIl.Emit(OpCodes.Stind_I4);
            incrementIl.Emit(OpCodes.Ret);
            script.Methods.Add(increment);
        }

        if (withReadonlyElementRead)
        {
            var read = new MethodDefinition(
                "ReadElementByAddress", MethodAttributes.Public, module.TypeSystem.Void);
            var readIl = read.Body.GetILProcessor();
            readIl.Emit(OpCodes.Ldarg_0);
            readIl.Emit(OpCodes.Ldfld, field);
            readIl.Emit(OpCodes.Ldc_I4_0);
            readIl.Emit(OpCodes.Readonly);
            readIl.Emit(OpCodes.Ldelema, elementType);
            readIl.Emit(OpCodes.Ldind_I4);
            readIl.Emit(OpCodes.Pop);
            readIl.Emit(OpCodes.Ret);
            script.Methods.Add(read);
        }

        if (withNoCheckAddress)
        {
            var read = new MethodDefinition(
                "ReadElementWithoutCheck", MethodAttributes.Public, module.TypeSystem.Void);
            var readIl = read.Body.GetILProcessor();
            readIl.Emit(OpCodes.Ldarg_0);
            readIl.Emit(OpCodes.Ldfld, field);
            readIl.Emit(OpCodes.Ldc_I4_0);
            readIl.Emit(OpCodes.No, (byte)4);
            readIl.Emit(OpCodes.Ldelema, elementType);
            readIl.Emit(OpCodes.Ldind_I4);
            readIl.Emit(OpCodes.Pop);
            readIl.Emit(OpCodes.Ret);
            script.Methods.Add(read);
        }

        // The baked manifest exactly as the source generator emits it: an array is a
        // dynamic array (kind 1) carrying its element tag under dynamicFields, with no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + ArrayScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"" + fieldName + "\",\"memberPath\":[\"" + fieldName + "\"],\"kind\":1,\"elementTag\":" +
                (manifestElementTag ?? elementTag) +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[]," +
                "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// serialized <c>System.String</c> field (tag 13, dynamic scalar) with a
    /// constructor initializer and a read+write site, plus the baked manifest naming
    /// it under <c>dynamicFields</c>. With <paramref name="withLdflda"/> a method
    /// takes the string field by address — the read-modify-writeback shape this
    /// stage rejects loudly.
    private static string BuildTier3StringFixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier3-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var greeter = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedGreeter",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(greeter);

        var message = new FieldDefinition("Message", FieldAttributes.Public, module.TypeSystem.String);
        greeter.Fields.Add(message);

        // Constructor with a string field initializer (`public string Message = "hi";`)
        // in the store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldstr, "hi");
        ctorIl.Emit(OpCodes.Stfld, message);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(ctor);

        // A read+write site: `Message = Message;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, message);
        tickIl.Emit(OpCodes.Stfld, message);
        tickIl.Emit(OpCodes.Ret);
        greeter.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, message);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            greeter.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: a string is a
        // dynamic scalar (kind 0) with value tag 13 under dynamicFields, carrying no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + GreeterFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"Message\",\"memberPath\":[\"Message\"],\"kind\":0,\"elementTag\":0,\"keyTag\":0," +
                "\"valueTag\":13,\"hasInitializer\":true,\"defaultValue\":\"hi\"," +
                "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-field categories — an <c>AssetRef&lt;NodeAsset&gt;</c> (tag 17), a
    /// <c>Node</c> (tag 18), and a <c>Camera3D</c> component (tag 18) — a constructor
    /// initializer, and a read+write site per field, plus the baked manifest naming
    /// them. With <paramref name="withLdflda"/> a method takes the node ref by address.
    private static string BuildTier2FixtureAssembly(bool withLdflda)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier2-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(mover);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetField = new FieldDefinition("AssetField", FieldAttributes.Public, assetRefInstance);
        var nodeField = new FieldDefinition("NodeField", FieldAttributes.Public, nodeType);
        var cameraField = new FieldDefinition("CameraField", FieldAttributes.Public, cameraType);
        mover.Fields.Add(assetField);
        mover.Fields.Add(nodeField);
        mover.Fields.Add(cameraField);

        // Constructor with a reference field initializer (`NodeField = null;`) in the
        // store-before-base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldnull);
        ctorIl.Emit(OpCodes.Stfld, nodeField);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        // A read+write site per field: `X = X;` for the two reference types, and an
        // AssetRef local round-trip that reads then writes the asset field.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, assetField);
        tickIl.Emit(OpCodes.Stfld, assetField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, nodeField);
        tickIl.Emit(OpCodes.Stfld, nodeField);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, cameraField);
        tickIl.Emit(OpCodes.Stfld, cameraField);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, nodeField);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it: each reference
        // is a 16-byte GUID slot (align 1) with the asset (17) or world (18) tag.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + RefMoverFqn + "\",\"typeId\":1,\"fixedFields\":[" +
                "{\"name\":\"AssetField\",\"rustType\":\"test\",\"memberPath\":[\"AssetField\"],\"size\":16,\"align\":1,\"typeTag\":17,\"hasInitializer\":true,\"defaultValue\":null}," +
                "{\"name\":\"NodeField\",\"rustType\":\"test\",\"memberPath\":[\"NodeField\"],\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null}," +
                "{\"name\":\"CameraField\",\"rustType\":\"test\",\"memberPath\":[\"CameraField\"],\"size\":16,\"align\":1,\"typeTag\":18,\"hasInitializer\":true,\"defaultValue\":null}]," +
                "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    public enum ScalarAddressFlaw
    {
        None,
        RefLocal,
        RefReturn,
        RefCall,
        Interlocked,
        Branch,
        MultiAliasWrite,
        GenericOverload,
    }

    private static string BuildTier46ScalarAddressFixture(ScalarAddressFlaw flaw)
    {
        var dir = Path.Combine(
            Path.GetTempPath(), "acacia-weaver-tier46-address-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);
        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                method => method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "AddressScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var vectorType = module.ImportReference(typeof(System.Numerics.Vector3));
        var vectorCtor = module.ImportReference(
            typeof(System.Numerics.Vector3).GetConstructor(
                new[] { typeof(float), typeof(float), typeof(float) }));
        var x = module.ImportReference(typeof(System.Numerics.Vector3).GetField("X"));
        var y = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Y"));
        var z = module.ImportReference(typeof(System.Numerics.Vector3).GetField("Z"));
        var toString = module.ImportReference(
            typeof(System.Numerics.Vector3).GetMethod(nameof(ToString), Type.EmptyTypes));
        var position = new FieldDefinition("Position", FieldAttributes.Public, vectorType);
        script.Fields.Add(position);

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_R4, 1f);
        ctorIl.Emit(OpCodes.Ldc_R4, 2f);
        ctorIl.Emit(OpCodes.Ldc_R4, 3f);
        ctorIl.Emit(OpCodes.Newobj, vectorCtor);
        ctorIl.Emit(OpCodes.Stfld, position);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var setX = new MethodDefinition("SetX", MethodAttributes.Public, module.TypeSystem.Void);
        var setXIl = setX.Body.GetILProcessor();
        setXIl.Emit(OpCodes.Ldarg_0);
        setXIl.Emit(OpCodes.Ldflda, position);
        setXIl.Emit(OpCodes.Ldc_R4, 5f);
        setXIl.Emit(OpCodes.Stfld, x);
        setXIl.Emit(OpCodes.Ret);
        script.Methods.Add(setX);

        var addY = new MethodDefinition("AddY", MethodAttributes.Public, module.TypeSystem.Void);
        var addYIl = addY.Body.GetILProcessor();
        addYIl.Emit(OpCodes.Ldarg_0);
        addYIl.Emit(OpCodes.Ldflda, position);
        addYIl.Emit(OpCodes.Ldflda, y);
        addYIl.Emit(OpCodes.Dup);
        addYIl.Emit(OpCodes.Ldind_R4);
        addYIl.Emit(OpCodes.Ldc_R4, 2f);
        addYIl.Emit(OpCodes.Add);
        addYIl.Emit(OpCodes.Stind_R4);
        addYIl.Emit(OpCodes.Ret);
        script.Methods.Add(addY);

        var readZ = new MethodDefinition("ReadZ", MethodAttributes.Public, module.TypeSystem.Void);
        var readZIl = readZ.Body.GetILProcessor();
        readZIl.Emit(OpCodes.Ldarg_0);
        readZIl.Emit(OpCodes.Ldflda, position);
        readZIl.Emit(OpCodes.Ldfld, z);
        readZIl.Emit(OpCodes.Pop);
        readZIl.Emit(OpCodes.Ret);
        script.Methods.Add(readZ);

        var format = new MethodDefinition("Format", MethodAttributes.Public, module.TypeSystem.Void);
        var formatIl = format.Body.GetILProcessor();
        formatIl.Emit(OpCodes.Ldarg_0);
        formatIl.Emit(OpCodes.Ldflda, position);
        formatIl.Emit(OpCodes.Call, toString);
        formatIl.Emit(OpCodes.Pop);
        formatIl.Emit(OpCodes.Ret);
        script.Methods.Add(format);

        if (flaw != ScalarAddressFlaw.None)
        {
            var bad = new MethodDefinition(
                "BadAddressUse", MethodAttributes.Public, module.TypeSystem.Void);
            var badIl = bad.Body.GetILProcessor();

            switch (flaw)
            {
                case ScalarAddressFlaw.RefLocal:
                    bad.Body.InitLocals = true;
                    var address = new VariableDefinition(new ByReferenceType(vectorType));
                    bad.Body.Variables.Add(address);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Stloc, address);
                    badIl.Emit(OpCodes.Ldloc, address);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.RefReturn:
                    bad.ReturnType = new ByReferenceType(vectorType);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    bad = null;
                    break;

                case ScalarAddressFlaw.RefCall:
                    var mutate = new MethodDefinition(
                        "Mutate",
                        MethodAttributes.Private | MethodAttributes.Static,
                        module.TypeSystem.Void);
                    mutate.Parameters.Add(new ParameterDefinition(
                        "value", ParameterAttributes.None, new ByReferenceType(vectorType)));
                    var mutateIl = mutate.Body.GetILProcessor();
                    mutateIl.Emit(OpCodes.Ldarg_0);
                    mutateIl.Emit(OpCodes.Ldc_R4, 9f);
                    mutateIl.Emit(OpCodes.Stfld, x);
                    mutateIl.Emit(OpCodes.Ret);
                    script.Methods.Add(mutate);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Call, mutate);
                    break;

                case ScalarAddressFlaw.Interlocked:
                    var exchange = module.ImportReference(
                        typeof(System.Threading.Interlocked).GetMethod(
                            nameof(System.Threading.Interlocked.Exchange),
                            new[] { typeof(float).MakeByRefType(), typeof(float) }));
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Ldflda, x);
                    badIl.Emit(OpCodes.Ldc_R4, 9f);
                    badIl.Emit(OpCodes.Call, exchange);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.Branch:
                    var target = Instruction.Create(OpCodes.Ldfld, z);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Br_S, target);
                    badIl.Append(target);
                    badIl.Emit(OpCodes.Pop);
                    break;

                case ScalarAddressFlaw.MultiAliasWrite:
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Dup);
                    badIl.Emit(OpCodes.Ldc_R4, 4f);
                    badIl.Emit(OpCodes.Stfld, x);
                    badIl.Emit(OpCodes.Ldc_R4, 5f);
                    badIl.Emit(OpCodes.Stfld, y);
                    break;

                case ScalarAddressFlaw.GenericOverload:
                    var fakeGeneric = new MethodReference(
                        nameof(ToString), module.TypeSystem.String, vectorType)
                    {
                        HasThis = true,
                    };
                    fakeGeneric.GenericParameters.Add(new GenericParameter("T", fakeGeneric));
                    var fakeCall = new GenericInstanceMethod(fakeGeneric);
                    fakeCall.GenericArguments.Add(module.TypeSystem.Int32);
                    badIl.Emit(OpCodes.Ldarg_0);
                    badIl.Emit(OpCodes.Ldflda, position);
                    badIl.Emit(OpCodes.Call, fakeCall);
                    badIl.Emit(OpCodes.Pop);
                    break;
            }

            if (bad is not null)
            {
                badIl.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
            }
        }

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        manifest.Fields.Add(new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal |
            FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":" +
                "\"Acacia.Weaver.TestFixtures.AddressScript\",\"typeId\":1,\"fixedFields\":[" +
                "{\"name\":\"Position\",\"rustType\":\"test\",\"memberPath\":[\"Position\"],\"size\":12,\"align\":4,\"typeTag\":9," +
                "\"hasInitializer\":true,\"defaultValue\":[1,2,3]}]," +
                "\"dynamicFields\":[],\"aggregateFields\":[]}]}\n",
        });

        WriteSchema4FixtureAssembly(assembly, dll);
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize the post-generator game-assembly shape described above. With
    /// <paramref name="withLdflda"/> an extra method takes the woven field by
    /// address — the read-modify-writeback shape this stage must reject loudly.
    private static string BuildTier1FixtureAssembly(
        bool withLdflda,
        bool withConstructorBodyWrite = false,
        bool withConstructorHelperWrite = false,
        bool withForeignConstructorWrite = false,
        bool withCrossInstanceConstructorWrite = false,
        bool withDelegatingConstructorWrite = false,
        bool withDerivedConstructorAccess = false,
        bool withSelfAliasWrite = false,
        bool withStaticHelperWrite = false,
        bool withOtherHelperCall = false,
        bool withOtherThenThisHelperCalls = false,
        bool withExternalStaticHelperWrite = false,
        bool withInterfaceDispatch = false,
        bool withImmediateDelegate = false,
        bool withDeferredDelegate = false,
        bool withExtendedValueTags = false,
        byte speedTag = 0,
        int speedSize = 4,
        int speedAlign = 4)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier1-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var mover = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedMover",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(mover);

        var speed = new FieldDefinition("Speed", FieldAttributes.Public, module.TypeSystem.Single);
        mover.Fields.Add(speed);
        if (withExtendedValueTags)
        {
            mover.Fields.Add(new FieldDefinition("Bias", FieldAttributes.Public, module.TypeSystem.SByte));
            mover.Fields.Add(new FieldDefinition("Capacity", FieldAttributes.Public, module.TypeSystem.UInt16));
            mover.Fields.Add(new FieldDefinition("Marker", FieldAttributes.Public, module.TypeSystem.Char));
        }

        // Constructor with a field initializer, in the store-before-base-call
        // order the C# compiler emits: `public float Speed = 10f;`.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Ldc_R4, 10f);
        ctorIl.Emit(OpCodes.Stfld, speed);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        if (withConstructorBodyWrite)
        {
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Ldc_R4, 20f);
            ctorIl.Emit(OpCodes.Stfld, speed);
        }
        MethodDefinition? initialize = null;
        if (withConstructorHelperWrite)
        {
            initialize = new MethodDefinition(
                "Initialize",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            var initializeIl = initialize.Body.GetILProcessor();
            initializeIl.Emit(OpCodes.Ldarg_0);
            initializeIl.Emit(OpCodes.Ldc_R4, 20f);
            initializeIl.Emit(OpCodes.Stfld, speed);
            initializeIl.Emit(OpCodes.Ret);
            mover.Methods.Add(initialize);

            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Call, initialize);
        }
        if (withSelfAliasWrite)
        {
            ctor.Body.InitLocals = true;
            var self = new VariableDefinition(mover);
            ctor.Body.Variables.Add(self);
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Stloc, self);
            ctorIl.Emit(OpCodes.Ldloc, self);
            ctorIl.Emit(OpCodes.Ldc_R4, 20f);
            ctorIl.Emit(OpCodes.Stfld, speed);
        }
        if (withStaticHelperWrite)
        {
            var staticHelper = new MethodDefinition(
                "InitializeStatic",
                MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            staticHelper.Parameters.Add(
                new ParameterDefinition("target", ParameterAttributes.None, mover));
            var helperIl = staticHelper.Body.GetILProcessor();
            helperIl.Emit(OpCodes.Ldarg_0);
            helperIl.Emit(OpCodes.Ldc_R4, 20f);
            helperIl.Emit(OpCodes.Stfld, speed);
            helperIl.Emit(OpCodes.Ret);
            mover.Methods.Add(staticHelper);
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Call, staticHelper);
        }
        if (withImmediateDelegate || withDeferredDelegate)
        {
            var callback = new MethodDefinition(
                "<.ctor>b__0_0",
                MethodAttributes.Private | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            var callbackIl = callback.Body.GetILProcessor();
            callbackIl.Emit(OpCodes.Ldarg_0);
            callbackIl.Emit(OpCodes.Ldc_R4, 20f);
            callbackIl.Emit(OpCodes.Stfld, speed);
            callbackIl.Emit(OpCodes.Ret);
            mover.Methods.Add(callback);
            var actionCtor = module.ImportReference(
                typeof(Action).GetConstructor(new[] { typeof(object), typeof(IntPtr) }));
            if (withImmediateDelegate)
            {
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldftn, callback);
                ctorIl.Emit(OpCodes.Newobj, actionCtor);
                ctorIl.Emit(OpCodes.Callvirt, module.ImportReference(typeof(Action).GetMethod("Invoke")));
            }
            else
            {
                var callbackField = new FieldDefinition(
                    "Callback",
                    FieldAttributes.Private,
                    module.ImportReference(typeof(Action)));
                mover.Fields.Add(callbackField);
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldarg_0);
                ctorIl.Emit(OpCodes.Ldftn, callback);
                ctorIl.Emit(OpCodes.Newobj, actionCtor);
                ctorIl.Emit(OpCodes.Stfld, callbackField);
            }
        }
        ctorIl.Emit(OpCodes.Ret);
        mover.Methods.Add(ctor);

        if (withCrossInstanceConstructorWrite)
        {
            var crossCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void);
            crossCtor.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, mover));
            var crossIl = crossCtor.Body.GetILProcessor();
            crossIl.Emit(OpCodes.Ldarg_0);
            crossIl.Emit(OpCodes.Ldc_R4, 10f);
            crossIl.Emit(OpCodes.Stfld, speed);
            crossIl.Emit(OpCodes.Ldarg_0);
            crossIl.Emit(OpCodes.Call, scriptBaseCtor);
            crossIl.Emit(OpCodes.Ldarg_1);
            crossIl.Emit(OpCodes.Ldc_R4, 20f);
            crossIl.Emit(OpCodes.Stfld, speed);
            crossIl.Emit(OpCodes.Ret);
            mover.Methods.Add(crossCtor);
        }

        if (withOtherHelperCall || withOtherThenThisHelperCalls)
        {
            var helper = new MethodDefinition(
                "InitializeOther",
                MethodAttributes.Public | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            var helperIl = helper.Body.GetILProcessor();
            helperIl.Emit(OpCodes.Ldarg_0);
            helperIl.Emit(OpCodes.Ldc_R4, 20f);
            helperIl.Emit(OpCodes.Stfld, speed);
            helperIl.Emit(OpCodes.Ret);
            mover.Methods.Add(helper);

            var otherCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void);
            otherCtor.Parameters.Add(new ParameterDefinition("other", ParameterAttributes.None, mover));
            var otherIl = otherCtor.Body.GetILProcessor();
            otherIl.Emit(OpCodes.Ldarg_0);
            otherIl.Emit(OpCodes.Ldc_R4, 10f);
            otherIl.Emit(OpCodes.Stfld, speed);
            otherIl.Emit(OpCodes.Ldarg_0);
            otherIl.Emit(OpCodes.Call, scriptBaseCtor);
            otherIl.Emit(OpCodes.Ldarg_1);
            otherIl.Emit(OpCodes.Call, helper);
            if (withOtherThenThisHelperCalls)
            {
                otherIl.Emit(OpCodes.Ldarg_0);
                otherIl.Emit(OpCodes.Call, helper);
            }
            otherIl.Emit(OpCodes.Ret);
            mover.Methods.Add(otherCtor);
        }

        if (withExternalStaticHelperWrite)
        {
            var helpers = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "ExternalHelpers",
                TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
                module.TypeSystem.Object);
            module.Types.Add(helpers);
            var apply = new MethodDefinition(
                "Apply",
                MethodAttributes.Public | MethodAttributes.Static | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            apply.Parameters.Add(new ParameterDefinition("target", ParameterAttributes.None, mover));
            var applyIl = apply.Body.GetILProcessor();
            applyIl.Emit(OpCodes.Ldarg_0);
            applyIl.Emit(OpCodes.Ldc_R4, 20f);
            applyIl.Emit(OpCodes.Stfld, speed);
            applyIl.Emit(OpCodes.Ret);
            helpers.Methods.Add(apply);

            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Ldarg_0));
            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Call, apply));
        }

        if (withInterfaceDispatch)
        {
            var initializer = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "IInitializer",
                TypeAttributes.Public | TypeAttributes.Interface | TypeAttributes.Abstract,
                module.TypeSystem.Object);
            module.Types.Add(initializer);
            var interfaceInitialize = new MethodDefinition(
                "Initialize",
                MethodAttributes.Public | MethodAttributes.Abstract | MethodAttributes.Virtual |
                MethodAttributes.NewSlot,
                module.TypeSystem.Void);
            initializer.Methods.Add(interfaceInitialize);
            mover.Interfaces.Add(new InterfaceImplementation(initializer));

            var implementation = new MethodDefinition(
                "Initialize",
                MethodAttributes.Public | MethodAttributes.Virtual | MethodAttributes.Final |
                MethodAttributes.NewSlot | MethodAttributes.HideBySig,
                module.TypeSystem.Void);
            var implementationIl = implementation.Body.GetILProcessor();
            implementationIl.Emit(OpCodes.Ldarg_0);
            implementationIl.Emit(OpCodes.Ldc_R4, 20f);
            implementationIl.Emit(OpCodes.Stfld, speed);
            implementationIl.Emit(OpCodes.Ret);
            implementation.Overrides.Add(interfaceInitialize);
            mover.Methods.Add(implementation);

            ctorIl.InsertBefore(ctorIl.Body.Instructions.Last(), Instruction.Create(OpCodes.Ldarg_0));
            ctorIl.InsertBefore(
                ctorIl.Body.Instructions.Last(),
                Instruction.Create(OpCodes.Callvirt, interfaceInitialize));
        }

        if (withDelegatingConstructorWrite)
        {
            var delegatingCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void);
            delegatingCtor.Parameters.Add(
                new ParameterDefinition("value", ParameterAttributes.None, module.TypeSystem.Int32));
            var delegatingIl = delegatingCtor.Body.GetILProcessor();
            delegatingIl.Emit(OpCodes.Ldarg_0);
            delegatingIl.Emit(OpCodes.Call, ctor);
            delegatingIl.Emit(OpCodes.Ldarg_0);
            delegatingIl.Emit(OpCodes.Ldarg_1);
            delegatingIl.Emit(OpCodes.Conv_R4);
            delegatingIl.Emit(OpCodes.Stfld, speed);
            delegatingIl.Emit(OpCodes.Ret);
            mover.Methods.Add(delegatingCtor);
        }

        if (withDerivedConstructorAccess)
        {
            var derived = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "DerivedMover",
                TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
                mover);
            module.Types.Add(derived);
            var derivedCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void);
            var derivedIl = derivedCtor.Body.GetILProcessor();
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Call, ctor);
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Ldfld, speed);
            derivedIl.Emit(OpCodes.Pop);
            derivedIl.Emit(OpCodes.Ldarg_0);
            derivedIl.Emit(OpCodes.Ldc_R4, 20f);
            derivedIl.Emit(OpCodes.Stfld, speed);
            derivedIl.Emit(OpCodes.Ret);
            derived.Methods.Add(derivedCtor);
        }

        if (withForeignConstructorWrite)
        {
            var writer = new TypeDefinition(
                "Acacia.Weaver.TestFixtures",
                "ForeignWriter",
                TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
                module.TypeSystem.Object);
            module.Types.Add(writer);
            var writerCtor = new MethodDefinition(
                ".ctor",
                MethodAttributes.Public | MethodAttributes.HideBySig |
                MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void);
            writerCtor.Parameters.Add(new ParameterDefinition("target", ParameterAttributes.None, mover));
            var writerIl = writerCtor.Body.GetILProcessor();
            writerIl.Emit(OpCodes.Ldarg_0);
            writerIl.Emit(OpCodes.Call, module.ImportReference(typeof(object).GetConstructor(Type.EmptyTypes)));
            writerIl.Emit(OpCodes.Ldarg_1);
            writerIl.Emit(OpCodes.Ldc_R4, 20f);
            writerIl.Emit(OpCodes.Stfld, speed);
            writerIl.Emit(OpCodes.Ret);
            writer.Methods.Add(writerCtor);
        }

        // A read+write site: `Speed = Speed + 1f;`.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var tickIl = tick.Body.GetILProcessor();
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldarg_0);
        tickIl.Emit(OpCodes.Ldfld, speed);
        tickIl.Emit(OpCodes.Ldc_R4, 1f);
        tickIl.Emit(OpCodes.Add);
        tickIl.Emit(OpCodes.Stfld, speed);
        tickIl.Emit(OpCodes.Ret);
        mover.Methods.Add(tick);

        if (withLdflda)
        {
            var grab = new MethodDefinition("Grab", MethodAttributes.Public, module.TypeSystem.Void);
            var grabIl = grab.Body.GetILProcessor();
            grabIl.Emit(OpCodes.Ldarg_0);
            grabIl.Emit(OpCodes.Ldflda, speed);
            grabIl.Emit(OpCodes.Pop);
            grabIl.Emit(OpCodes.Ret);
            mover.Methods.Add(grab);
        }

        // The baked manifest exactly as the source generator emits it (float:
        // size 4, align 4, type tag 0).
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        string extendedFields = withExtendedValueTags
            ? ",{\"name\":\"Bias\",\"rustType\":\"test\",\"memberPath\":[\"Bias\"],\"size\":1,\"align\":1,\"typeTag\":14,\"hasInitializer\":false,\"defaultValue\":0}" +
              ",{\"name\":\"Capacity\",\"rustType\":\"test\",\"memberPath\":[\"Capacity\"],\"size\":2,\"align\":2,\"typeTag\":15,\"hasInitializer\":false,\"defaultValue\":0}" +
              ",{\"name\":\"Marker\",\"rustType\":\"test\",\"memberPath\":[\"Marker\"],\"size\":2,\"align\":2,\"typeTag\":16,\"hasInitializer\":false,\"defaultValue\":0}"
            : string.Empty;
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + MoverFqn + "\",\"typeId\":1," +
                "\"fixedFields\":[{\"name\":\"Speed\",\"rustType\":\"test\",\"memberPath\":[\"Speed\"],\"size\":" + speedSize +
                ",\"align\":" + speedAlign + ",\"typeTag\":" + speedTag +
                ",\"hasInitializer\":true,\"defaultValue\":10.0}" +
                extendedFields + "],\"dynamicFields\":[],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        // Mirror a real game output layout: the engine sits next to the game
        // assembly, so ILVerify's assembly-directory reference glob resolves it.
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — List<T> field is rewritten onto the live AcaciaScriptList<T>
    // view (member redirect, foreach retype, interface/LINQ escape, whole-list
    // assignment → set-all, loud diagnostics for the unweavable shapes)
    // ------------------------------------------------------------------

    private const string ListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedListScript";

    private enum ListFixtureFlaw
    {
        None,
        UnsupportedMember,
        ConcreteSink,
        Ldflda,
        ObjectEscape,
        MixedEnumeratorProducer,
        MixedCompoundLocal,
        CompoundLocalAddress,
    }

    /// A call/newobj whose receiver-or-return type is the concrete BCL
    /// <c>List&lt;T&gt;</c> or its struct enumerator — none may survive the weave.
    private static bool CallTargetsList(Instruction instruction) =>
        (instruction.OpCode == OpCodes.Call || instruction.OpCode == OpCodes.Callvirt ||
         instruction.OpCode == OpCodes.Newobj) &&
        instruction.Operand is MethodReference reference &&
        reference.DeclaringType?.Resolve()?.FullName is
            "System.Collections.Generic.List`1" or "System.Collections.Generic.List`1/Enumerator";

    [Fact]
    public void Tier4_weave_rewrites_value_list_field_to_live_view()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        // The list field is gone and, like an array, no same-named property replaced
        // it: access is redirected onto the live view in place.
        Assert.DoesNotContain(type.Fields, f => f.Name == "Values");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Values");

        // The per-field shim getter + set-all forwarder + instance shim cache.
        var getter = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListShim");
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Values>k__ListSetAll");
        Assert.Single(type.Fields, f => f.Name == "<Values>k__ListShimCache");

        // The getter lazily binds the view via CreateListShim; the set-all forwarder
        // routes a whole-list assignment through the fixed-width value helper.
        Assert.Equal(1, CountCalls(getter.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));

        // Tick's seven member sites: every ldfld became a shim-getter call, every
        // List<T> member call was redirected to the identically-named view member, and
        // no managed list materialization or List<T> call survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);
        Assert.Equal(7, CountCalls(tick.Body.Instructions, "<Values>k__ListShim"));
        foreach (var member in new[]
                     { "Add", "get_Count", "get_Item", "set_Item", "Contains", "Clear", "ToArray" })
        {
            Assert.Equal(1, CountCalls(tick.Body.Instructions, member));
        }

        // foreach: the GetEnumerator call is redirected, the struct-enumerator local is
        // retyped to the view's enumerator, and no List<T>(/Enumerator) call remains.
        var loop = type.Methods.Single(m => m.Name == "Loop");
        Assert.DoesNotContain(loop.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(loop.Body.Instructions, CallTargetsList);
        Assert.Equal(1, CountCalls(loop.Body.Instructions, "<Values>k__ListShim"));
        Assert.Contains(loop.Body.Variables, v =>
            v.VariableType.Resolve()?.FullName == "Acacia.Engine.AcaciaScriptList`1/Enumerator");

        // A whole-list assignment (`Values = new List<int>()`) and a null assignment
        // both become set-all forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Values>k__ListSetAll"));
        var setNull = type.Methods.Single(m => m.Name == "SetNull");
        Assert.DoesNotContain(setNull.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(setNull.Body.Instructions, "<Values>k__ListSetAll"));

        // Used through an IEnumerable<T> sink the list stays a live view: the ldfld
        // became a shim getter and the sink call was left untouched (no copy).
        var escape = type.Methods.Single(m => m.Name == "Escape");
        Assert.DoesNotContain(escape.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "<Values>k__ListShim"));
        Assert.Equal(1, CountCalls(escape.Body.Instructions, "Consume"));

        // The constructor's field-initializer store was dropped: native storage is
        // authoritative and unattached during construction.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // A dynamic list has no fixed blob slot, so its woven-table record is
        // name:0:0:20 (offset 0, size 0, dynamic-list tag 20).
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Values:0:0:241", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier4_weave_rewrites_string_list_field_through_string_helpers()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);

        Assert.DoesNotContain(type.Fields, f => f.Name == "Names");
        Assert.DoesNotContain(type.Properties, p => p.Name == "Names");

        // A string list is variable-width, so the set-all forwarder routes through the
        // string whole-list helper, never the fixed-width value helper.
        var setAll = Assert.Single(type.Methods, m => m.Name == "<Names>k__ListSetAll");
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, "WriteWholeListStrings"));
        Assert.Equal(0, CountCalls(setAll.Body.Instructions, "WriteWholeListValue"));

        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        Assert.Equal("Names:0:0:241", (string)attribute.ConstructorArguments[0].Value);
    }

    [Fact]
    public void Tier46_weave_rewrites_list_compound_indexers()
    {
        var dll = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None, stringElement: false, withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(ListScriptFqn);
        var spilled = type.Methods.Single(m => m.Name == "CompoundSpill");
        Assert.Contains(spilled.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName == "Acacia.Engine.AcaciaScriptList`1");

        foreach (string methodName in new[] { "CompoundSpill", "PrefixIncrement", "PostfixIncrement" })
        {
            var method = type.Methods.Single(m => m.Name == methodName);
            Assert.DoesNotContain(method.Body.Instructions, CallTargetsList);
            Assert.Equal(1, CountCalls(method.Body.Instructions, "<Values>k__ListShim"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "get_Item"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "set_Item"));
        }
    }

    [Fact]
    public void Tier4_woven_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        foreach (var stringElement in new[] { false, true })
        {
            var unwoven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            var woven = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));

            // The redirected member calls, the retyped foreach enumerator (struct local,
            // constrained. dispose), the set-all forwarders, and the dropped ctor
            // initializer must be fully verifiable IL, on both element shapes.
            Assert.Empty(RunIlVerify(ilverify, unwoven));
            Assert.Empty(RunIlVerify(ilverify, woven));
        }
    }

    [Fact]
    public void Tier4_list_weave_is_idempotent()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.None, stringElement: false);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        // A second weave sees the marker and short-circuits: the field-weave pass does
        // not run again (no double rewrite of the already-woven live-view sites).
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_unsupported_list_member()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.UnsupportedMember, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("Reverse", ex.Message);
        Assert.Contains("no live-view equivalent", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_concrete_list_sink()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.ConcreteSink, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("stored into a concrete List<T> slot", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_ldflda_of_list_field()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.Ldflda, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ldflda", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);

        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_list_object_escape()
    {
        var dll = BuildTier4ListFixtureAssembly(ListFixtureFlaw.ObjectEscape, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("System.Object::ReferenceEquals", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier4_weave_errors_loudly_on_mixed_list_enumerator_producers()
    {
        var dll = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.MixedEnumeratorProducer, stringElement: false);

        var ex = Assert.Throws<WeaverException>(() => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("mixed or non-woven collection producers", ex.Message);
        Assert.Contains(ListScriptFqn + ".Values", ex.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Tier46_list_compound_indexer_unsafe_locals_are_rejected()
    {
        foreach (ListFixtureFlaw flaw in new[]
                 { ListFixtureFlaw.MixedCompoundLocal, ListFixtureFlaw.CompoundLocalAddress })
        {
            var dll = BuildTier4ListFixtureAssembly(flaw, stringElement: false);
            var ex = Assert.Throws<WeaverException>(
                () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
            Assert.Contains("stored into a concrete List<T> slot", ex.Message);
            Assert.Contains(ListScriptFqn + ".Values", ex.Message);
            Assert.Null(Weaver.Inspect(dll));
        }
    }

    [Fact]
    public void Tier4_list_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None, stringElement: false, manifestElementTag: 23);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", ex.Message);
    }

    [Fact]
    public void Tier4_list_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None, stringElement: false, manifestElementTag: 13);
        var ex = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", ex.Message);
        Assert.Contains("maps to tag 1", ex.Message);
    }

    /// Synthesize a post-generator game assembly whose one script carries a single
    /// <c>List&lt;T&gt;</c> field (a <c>List&lt;int&gt;</c> with tag-1 value elements, or
    /// a <c>List&lt;string&gt;</c> with tag-13 string elements), a constructor
    /// initializer, a spread of member sites (Add/Count/indexer/Contains/Clear/ToArray),
    /// a <c>foreach</c>, an <c>IEnumerable&lt;T&gt;</c> hand-off, and whole-list/null
    /// reassignments, plus the baked manifest naming it under <c>dynamicFields</c> as a
    /// dynamic list (kind 2). A non-<see cref="ListFixtureFlaw.None"/> flaw adds one
    /// unweavable site (an unsupported member, a concrete-<c>List&lt;T&gt;</c> sink, or
    /// an <c>ldflda</c>) the weave must reject loudly.
    private static string BuildTier4ListFixtureAssembly(
        ListFixtureFlaw flaw,
        bool stringElement,
        byte? manifestElementTag = null,
        bool withCompoundIndexers = false)
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-list-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(
                m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        byte elementTag = stringElement ? (byte)13 : (byte)1;
        string fieldName = stringElement ? "Names" : "Values";

        // Import the concrete BCL List<T> surface via reflection so the fixture carries
        // real member signatures (the shape Roslyn emits), not hand-built refs.
        Type listClrType = stringElement ? typeof(List<string>) : typeof(List<int>);
        Type enumClrType = stringElement ? typeof(List<string>.Enumerator) : typeof(List<int>.Enumerator);
        Type enumerableClrType = stringElement ? typeof(IEnumerable<string>) : typeof(IEnumerable<int>);

        var listType = module.ImportReference(listClrType);
        var listCtor = module.ImportReference(listClrType.GetConstructor(Type.EmptyTypes));
        var addM = module.ImportReference(listClrType.GetMethod("Add"));
        var getCount = module.ImportReference(listClrType.GetMethod("get_Count"));
        var getItem = module.ImportReference(listClrType.GetMethod("get_Item"));
        var setItem = module.ImportReference(listClrType.GetMethod("set_Item"));
        var containsM = module.ImportReference(listClrType.GetMethod("Contains"));
        var clearM = module.ImportReference(listClrType.GetMethod("Clear"));
        var toArrayM = module.ImportReference(listClrType.GetMethod("ToArray"));
        var getEnumerator = module.ImportReference(listClrType.GetMethod("GetEnumerator", Type.EmptyTypes));
        var enumTypeRef = module.ImportReference(enumClrType);
        var enumGetCurrent = module.ImportReference(enumClrType.GetMethod("get_Current"));
        var enumMoveNext = module.ImportReference(enumClrType.GetMethod("MoveNext"));
        var disposeM = module.ImportReference(typeof(IDisposable).GetMethod("Dispose"));
        var enumerableTypeRef = module.ImportReference(enumerableClrType);

        var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
        script.Fields.Add(field);

        void EmitValue(ILProcessor il)
        {
            if (stringElement)
            {
                il.Emit(OpCodes.Ldstr, "x");
            }
            else
            {
                il.Emit(OpCodes.Ldc_I4_7);
            }
        }

        // Constructor with a `Field = new List<T>();` initializer in the store-before-
        // base-call order the C# compiler emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Newobj, listCtor);
        ctorIl.Emit(OpCodes.Stfld, field);
        ctorIl.Emit(OpCodes.Ldarg_0);
        ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Add, Count, indexer get, indexer set, Contains, Clear, ToArray.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        var t = tick.Body.GetILProcessor();
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); EmitValue(t); t.Emit(OpCodes.Callvirt, addM);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, getCount); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Ldc_I4_0);
        t.Emit(OpCodes.Callvirt, getItem); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Ldc_I4_1); EmitValue(t);
        t.Emit(OpCodes.Callvirt, setItem);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); EmitValue(t);
        t.Emit(OpCodes.Callvirt, containsM); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, clearM);
        t.Emit(OpCodes.Ldarg_0); t.Emit(OpCodes.Ldfld, field); t.Emit(OpCodes.Callvirt, toArrayM); t.Emit(OpCodes.Pop);
        t.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        if (withCompoundIndexers)
        {
            if (stringElement)
            {
                throw new InvalidOperationException("Compound list fixture requires List<int>.");
            }

            var getCompoundIndex = new MethodDefinition(
                "GetCompoundIndex",
                MethodAttributes.Private | MethodAttributes.Static,
                module.TypeSystem.Int32);
            var indexIl = getCompoundIndex.Body.GetILProcessor();
            indexIl.Emit(OpCodes.Ldc_I4_0);
            indexIl.Emit(OpCodes.Ret);
            script.Methods.Add(getCompoundIndex);

            var spill = new MethodDefinition(
                "CompoundSpill", MethodAttributes.Public, module.TypeSystem.Void);
            spill.Body.InitLocals = true;
            var spillReceiver = new VariableDefinition(listType);
            var spillIndex = new VariableDefinition(module.TypeSystem.Int32);
            spill.Body.Variables.Add(spillReceiver);
            spill.Body.Variables.Add(spillIndex);
            var spi = spill.Body.GetILProcessor();
            spi.Emit(OpCodes.Ldarg_0);
            spi.Emit(OpCodes.Ldfld, field);
            spi.Emit(OpCodes.Stloc_0);
            spi.Emit(OpCodes.Call, getCompoundIndex);
            spi.Emit(OpCodes.Stloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Callvirt, getItem);
            spi.Emit(OpCodes.Ldc_I4_1);
            spi.Emit(OpCodes.Add);
            spi.Emit(OpCodes.Callvirt, setItem);
            spi.Emit(OpCodes.Ret);
            script.Methods.Add(spill);

            MethodDefinition BuildIncrement(string name, bool postfix)
            {
                var increment = new MethodDefinition(
                    name, MethodAttributes.Public, module.TypeSystem.Int32);
                increment.Body.InitLocals = true;
                var index = new VariableDefinition(module.TypeSystem.Int32);
                var value = new VariableDefinition(module.TypeSystem.Int32);
                increment.Body.Variables.Add(index);
                increment.Body.Variables.Add(value);
                var ii = increment.Body.GetILProcessor();
                ii.Emit(OpCodes.Ldarg_0);
                ii.Emit(OpCodes.Ldfld, field);
                ii.Emit(OpCodes.Call, getCompoundIndex);
                ii.Emit(OpCodes.Stloc_0);
                ii.Emit(OpCodes.Dup);
                ii.Emit(OpCodes.Ldloc_0);
                ii.Emit(OpCodes.Callvirt, getItem);
                if (postfix)
                {
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                }
                else
                {
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                }
                ii.Emit(OpCodes.Callvirt, setItem);
                ii.Emit(OpCodes.Ldloc_1);
                ii.Emit(OpCodes.Ret);
                script.Methods.Add(increment);
                return increment;
            }

            BuildIncrement("PrefixIncrement", postfix: false);
            BuildIncrement("PostfixIncrement", postfix: true);
        }

        // Whole-list reassignment in a non-constructor: `Field = new List<T>();`.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var r = replace.Body.GetILProcessor();
        r.Emit(OpCodes.Ldarg_0); r.Emit(OpCodes.Newobj, listCtor); r.Emit(OpCodes.Stfld, field); r.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        // Null assignment: `Field = null;`.
        var setNull = new MethodDefinition("SetNull", MethodAttributes.Public, module.TypeSystem.Void);
        var s = setNull.Body.GetILProcessor();
        s.Emit(OpCodes.Ldarg_0); s.Emit(OpCodes.Ldnull); s.Emit(OpCodes.Stfld, field); s.Emit(OpCodes.Ret);
        script.Methods.Add(setNull);

        // A static sink taking IEnumerable<T> (the LINQ/interface hand-off shape).
        var consume = new MethodDefinition(
            "Consume",
            MethodAttributes.Private | MethodAttributes.Static | MethodAttributes.HideBySig,
            module.TypeSystem.Void);
        consume.Parameters.Add(new ParameterDefinition("items", ParameterAttributes.None, enumerableTypeRef));
        consume.Body.GetILProcessor().Emit(OpCodes.Ret);
        script.Methods.Add(consume);

        var escape = new MethodDefinition("Escape", MethodAttributes.Public, module.TypeSystem.Void);
        var e = escape.Body.GetILProcessor();
        e.Emit(OpCodes.Ldarg_0); e.Emit(OpCodes.Ldfld, field); e.Emit(OpCodes.Call, consume); e.Emit(OpCodes.Ret);
        script.Methods.Add(escape);

        // foreach (var x in Field) { } exactly as Roslyn lowers it: struct enumerator
        // in a local, MoveNext/Current via ldloca, try/finally with a constrained.
        // IDisposable.Dispose.
        var loop = new MethodDefinition("Loop", MethodAttributes.Public, module.TypeSystem.Void);
        loop.Body.InitLocals = true;
        var enumLocal = new VariableDefinition(enumTypeRef);
        loop.Body.Variables.Add(enumLocal);
        var l = loop.Body.GetILProcessor();

        var bodyStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var current = Instruction.Create(OpCodes.Call, enumGetCurrent);
        var popCurrent = Instruction.Create(OpCodes.Pop);
        var checkStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var moveNext = Instruction.Create(OpCodes.Call, enumMoveNext);
        var afterRet = Instruction.Create(OpCodes.Ret);
        var brToCheck = Instruction.Create(OpCodes.Br_S, checkStart);
        var brtrueBody = Instruction.Create(OpCodes.Brtrue_S, bodyStart);
        var leaveAfter = Instruction.Create(OpCodes.Leave_S, afterRet);
        var finStart = Instruction.Create(OpCodes.Ldloca_S, enumLocal);
        var constrained = Instruction.Create(OpCodes.Constrained, enumTypeRef);
        var dispose = Instruction.Create(OpCodes.Callvirt, disposeM);
        var endFinally = Instruction.Create(OpCodes.Endfinally);

        l.Emit(OpCodes.Ldarg_0);
        l.Emit(OpCodes.Ldfld, field);
        l.Emit(OpCodes.Callvirt, getEnumerator);
        l.Emit(OpCodes.Stloc, enumLocal);
        l.Append(brToCheck);
        l.Append(bodyStart);
        l.Append(current);
        l.Append(popCurrent);
        l.Append(checkStart);
        l.Append(moveNext);
        l.Append(brtrueBody);
        l.Append(leaveAfter);
        l.Append(finStart);
        l.Append(constrained);
        l.Append(dispose);
        l.Append(endFinally);
        l.Append(afterRet);
        loop.Body.ExceptionHandlers.Add(new ExceptionHandler(ExceptionHandlerType.Finally)
        {
            TryStart = brToCheck,
            TryEnd = finStart,
            HandlerStart = finStart,
            HandlerEnd = afterRet,
        });
        script.Methods.Add(loop);

        switch (flaw)
        {
            case ListFixtureFlaw.UnsupportedMember:
                {
                    // `Field.Reverse();` — an in-place List<T> member the live view has no
                    // equivalent for.
                    var reverse = module.ImportReference(listClrType.GetMethod("Reverse", Type.EmptyTypes));
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Callvirt, reverse);
                    b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.ConcreteSink:
                {
                    // `List<T> leaked = this.Field;` — a hand-off to a concrete List<T> slot.
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(listType));
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Stloc_0); b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.Ldflda:
                {
                    // The list field taken by managed address.
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldflda, field); b.Emit(OpCodes.Pop); b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.ObjectEscape:
                {
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Ldnull);
                    b.Emit(OpCodes.Call, module.ImportReference(typeof(object).GetMethod(
                        "ReferenceEquals", new[] { typeof(object), typeof(object) })!));
                    b.Emit(OpCodes.Pop); b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.MixedEnumeratorProducer:
                {
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    bad.Parameters.Add(new ParameterDefinition(
                        "other", ParameterAttributes.None, listType));
                    bad.Body.InitLocals = true;
                    var mixed = new VariableDefinition(enumTypeRef);
                    bad.Body.Variables.Add(mixed);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field);
                    b.Emit(OpCodes.Callvirt, getEnumerator); b.Emit(OpCodes.Stloc, mixed);
                    b.Emit(OpCodes.Ldarg_1); b.Emit(OpCodes.Callvirt, getEnumerator);
                    b.Emit(OpCodes.Stloc, mixed);
                    b.Emit(OpCodes.Ldloca, mixed); b.Emit(OpCodes.Call, enumMoveNext); b.Emit(OpCodes.Pop);
                    b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.MixedCompoundLocal:
                {
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    bad.Parameters.Add(new ParameterDefinition(
                        "other", ParameterAttributes.None, listType));
                    bad.Body.InitLocals = true;
                    var receiver = new VariableDefinition(listType);
                    bad.Body.Variables.Add(receiver);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Stloc, receiver);
                    b.Emit(OpCodes.Ldarg_1); b.Emit(OpCodes.Stloc, receiver);
                    b.Emit(OpCodes.Ldloc, receiver); b.Emit(OpCodes.Ldc_I4_0);
                    b.Emit(OpCodes.Ldloc, receiver); b.Emit(OpCodes.Ldc_I4_0);
                    b.Emit(OpCodes.Callvirt, getItem); b.Emit(OpCodes.Ldc_I4_1); b.Emit(OpCodes.Add);
                    b.Emit(OpCodes.Callvirt, setItem); b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }

            case ListFixtureFlaw.CompoundLocalAddress:
                {
                    var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
                    bad.Body.InitLocals = true;
                    var receiver = new VariableDefinition(listType);
                    bad.Body.Variables.Add(receiver);
                    var b = bad.Body.GetILProcessor();
                    b.Emit(OpCodes.Ldarg_0); b.Emit(OpCodes.Ldfld, field); b.Emit(OpCodes.Stloc, receiver);
                    b.Emit(OpCodes.Ldloca, receiver); b.Emit(OpCodes.Pop);
                    b.Emit(OpCodes.Ldloc, receiver); b.Emit(OpCodes.Ldc_I4_0);
                    b.Emit(OpCodes.Ldloc, receiver); b.Emit(OpCodes.Ldc_I4_0);
                    b.Emit(OpCodes.Callvirt, getItem); b.Emit(OpCodes.Ldc_I4_1); b.Emit(OpCodes.Add);
                    b.Emit(OpCodes.Callvirt, setItem); b.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    break;
                }
        }

        // The baked manifest exactly as the source generator emits it: a list is a
        // dynamic list (kind 2) carrying its element tag under dynamicFields, with no
        // fixed blob field of its own.
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + ListScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[{\"name\":\"" + fieldName + "\",\"memberPath\":[\"" + fieldName + "\"],\"kind\":2,\"elementTag\":" +
                (manifestElementTag ?? elementTag) +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[]," +
                "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4 — reference-element collections. An array or List<T> whose element
    // is an AssetRef<T> (tag 17), a Node, or a Component (tag 18) is stored as a
    // 16-byte GUID element and weaves through the reference helpers/factories,
    // exactly like a fixed reference field resolves per access.
    // ------------------------------------------------------------------

    private const string RefArrayScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefArrayScript";
    private const string RefListScriptFqn = "Acacia.Weaver.TestFixtures.SynthesizedRefListScript";

    [Fact]
    public void Tier4_weave_rewrites_ref_array_fields_through_ref_helpers()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefArrayScriptFqn);

        // Each reference-element array field is gone, replaced in place by per-field
        // element forwarders (no same-named property, exactly like a value array).
        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // AssetRef elements route through the asset helpers; Node elements through the
        // node helpers; Component elements through the component helpers -- never the
        // fixed-width value helpers.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArrayGet");
        var assetSet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySet");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ArraySetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "ReadArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSet.Body.Instructions, "WriteArrayElementAssetRef"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteArrayAssetRefValue"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "ReadArrayElementValue"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArrayGet");
        var nodeSet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySet");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ArraySetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "ReadArrayElementNode"));
        Assert.Equal(1, CountCalls(nodeSet.Body.Instructions, "WriteArrayElementNodeRef"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteArrayNodeRefValue"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArrayGet");
        var cameraSet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySet");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ArraySetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "ReadArrayElementComponent"));
        Assert.Equal(1, CountCalls(cameraSet.Body.Instructions, "WriteArrayElementComponentRef"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteArrayComponentRefValue"));

        // Element accesses in Tick were fused: no managed array materialization survives.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, i =>
            i.OpCode == OpCodes.Ldelem_Any || i.OpCode == OpCodes.Ldelem_Ref ||
            i.OpCode == OpCodes.Stelem_Any || i.OpCode == OpCodes.Stelem_Ref || i.OpCode == OpCodes.Ldlen);

        // The whole-array reassignments became SetAll forwarder calls, not stfld.
        var replace = type.Methods.Single(m => m.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, i => i.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Assets>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Nodes>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<Cameras>k__ArraySetAll"));

        // The ctor's field-initializer stores were dropped: native storage is authoritative.
        var ctor = type.Methods.Single(m => m.IsConstructor && !m.IsStatic);
        Assert.DoesNotContain(ctor.Body.Instructions, i => i.OpCode == OpCodes.Stfld);

        // Each dynamic array carries a name:0:0:19 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[0].Value;
        Assert.Contains("Assets:0:0:240", record);
        Assert.Contains("Nodes:0:0:240", record);
        Assert.Contains("Cameras:0:0:240", record);
    }

    [Fact]
    public void Tier4_woven_ref_array_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefArrayFixtureAssembly();
        var woven = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        // The fused reference-element accessors (generic asset/node/component helper
        // calls threading the field name) and the dropped ctor initializers must all
        // be fully verifiable IL.
        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_array_weave_is_idempotent()
    {
        var dll = BuildTier4RefArrayFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    [Fact]
    public void Tier4_weave_rewrites_ref_list_fields_through_ref_factories()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        var result = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.Contains("tier1-field-weave", result.AppliedPasses);

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(RefListScriptFqn);

        foreach (var f in new[] { "Assets", "Nodes", "Cameras" })
        {
            Assert.DoesNotContain(type.Fields, fld => fld.Name == f);
            Assert.DoesNotContain(type.Properties, p => p.Name == f);
        }

        // The getter for each field binds the matching reference factory (which bakes
        // the tag and the resolve/extract marshaling); the set-all forwarder routes the
        // whole-list assignment through the matching reference writer.
        var assetGet = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListShim");
        var assetSetAll = Assert.Single(type.Methods, m => m.Name == "<Assets>k__ListSetAll");
        Assert.Equal(1, CountCalls(assetGet.Body.Instructions, "CreateAssetRefListShim"));
        Assert.Equal(0, CountCalls(assetGet.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(assetSetAll.Body.Instructions, "WriteWholeListAssetRefs"));

        var nodeGet = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListShim");
        var nodeSetAll = Assert.Single(type.Methods, m => m.Name == "<Nodes>k__ListSetAll");
        Assert.Equal(1, CountCalls(nodeGet.Body.Instructions, "CreateNodeRefListShim"));
        Assert.Equal(1, CountCalls(nodeSetAll.Body.Instructions, "WriteWholeListNodeRefs"));

        var cameraGet = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListShim");
        var cameraSetAll = Assert.Single(type.Methods, m => m.Name == "<Cameras>k__ListSetAll");
        Assert.Equal(1, CountCalls(cameraGet.Body.Instructions, "CreateComponentRefListShim"));
        Assert.Equal(1, CountCalls(cameraSetAll.Body.Instructions, "WriteWholeListComponentRefs"));

        // No managed List<T> materialization survives in Tick.
        var tick = type.Methods.Single(m => m.Name == "Tick");
        Assert.DoesNotContain(tick.Body.Instructions, i => i.OpCode == OpCodes.Ldfld);
        Assert.DoesNotContain(tick.Body.Instructions, CallTargetsList);

        // Each dynamic list carries a name:0:0:20 woven-table record.
        var attribute = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        var record = (string)attribute.ConstructorArguments[0].Value;
        Assert.Contains("Assets:0:0:241", record);
        Assert.Contains("Nodes:0:0:241", record);
        Assert.Contains("Cameras:0:0:241", record);
    }

    [Fact]
    public void Tier4_woven_ref_list_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier4RefListFixtureAssembly();
        var woven = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Tier4_ref_list_weave_is_idempotent()
    {
        var dll = BuildTier4RefListFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        var second = Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        Assert.DoesNotContain("tier1-field-weave", second.AppliedPasses);
    }

    /// Rebind a member reference (imported from an open generic definition) onto a
    /// closed <see cref="GenericInstanceType"/> host, so its <c>T</c>-typed signature
    /// resolves at the element type -- the shape Roslyn emits for a
    /// <c>List&lt;EngineType&gt;</c> member call.
    private static MethodReference MakeHostInstanceGeneric(MethodReference self, GenericInstanceType instance)
    {
        var reference = new MethodReference(self.Name, self.ReturnType, instance)
        {
            HasThis = self.HasThis,
            ExplicitThis = self.ExplicitThis,
            CallingConvention = self.CallingConvention,
        };
        foreach (var parameter in self.Parameters)
        {
            reference.Parameters.Add(new ParameterDefinition(parameter.ParameterType));
        }

        foreach (var generic in self.GenericParameters)
        {
            reference.GenericParameters.Add(new GenericParameter(generic.Name, reference));
        }

        return reference;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element array categories -- <c>AssetRef&lt;NodeAsset&gt;[]</c> (tag 17),
    /// <c>Node[]</c> (tag 18), and <c>Camera3D[]</c> (tag 18) -- each with a constructor
    /// initializer, an element read + element write + length read in Tick, and a
    /// whole-array reassignment in Replace, plus the baked manifest naming them under
    /// dynamicFields as dynamic arrays (kind 1).
    private static string BuildTier4RefArrayFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-refarray-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefArrayScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        var assetsField = new FieldDefinition("Assets", FieldAttributes.Public, new ArrayType(assetRefInstance));
        var nodesField = new FieldDefinition("Nodes", FieldAttributes.Public, new ArrayType(nodeType));
        var camerasField = new FieldDefinition("Cameras", FieldAttributes.Public, new ArrayType(cameraType));
        script.Fields.Add(assetsField);
        script.Fields.Add(nodesField);
        script.Fields.Add(camerasField);

        // Constructor: `Assets = new AssetRef<NodeAsset>[3]; Nodes = new Node[3];
        // Cameras = new Camera3D[3];` in the store-before-base-call order Roslyn emits.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, assetRefInstance); ctorIl.Emit(OpCodes.Stfld, assetsField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, nodeType); ctorIl.Emit(OpCodes.Stfld, nodesField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Ldc_I4_3); ctorIl.Emit(OpCodes.Newarr, cameraType); ctorIl.Emit(OpCodes.Stfld, camerasField);
        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: one element read + one element write + one length read per field. The
        // AssetRef element is a struct (ldelem.any/stelem.any of a default local); the
        // Node/Component elements are references (ldelem.ref/stelem.ref of null).
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();

        // AssetRef element: read `_ = Assets[0];`, write `Assets[1] = default;`, `_ = Assets.Length;`.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Any, assetRefInstance); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldc_I4_1);
        tickIl.Emit(OpCodes.Ldloca_S, assetLocal); tickIl.Emit(OpCodes.Initobj, assetRefInstance); tickIl.Emit(OpCodes.Ldloc, assetLocal);
        tickIl.Emit(OpCodes.Stelem_Any, assetRefInstance);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, assetsField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Node element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, nodesField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);

        // Component element: read/write/length.
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_0); tickIl.Emit(OpCodes.Ldelem_Ref); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldc_I4_1); tickIl.Emit(OpCodes.Ldnull); tickIl.Emit(OpCodes.Stelem_Ref);
        tickIl.Emit(OpCodes.Ldarg_0); tickIl.Emit(OpCodes.Ldfld, camerasField); tickIl.Emit(OpCodes.Ldlen); tickIl.Emit(OpCodes.Conv_I4); tickIl.Emit(OpCodes.Pop);
        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-array reassignment per field.
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, assetRefInstance); replaceIl.Emit(OpCodes.Stfld, assetsField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, nodeType); replaceIl.Emit(OpCodes.Stfld, nodesField);
        replaceIl.Emit(OpCodes.Ldarg_0); replaceIl.Emit(OpCodes.Ldc_I4_2); replaceIl.Emit(OpCodes.Newarr, cameraType); replaceIl.Emit(OpCodes.Stfld, camerasField);
        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + RefArrayScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"memberPath\":[\"Assets\"],\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Nodes\",\"memberPath\":[\"Nodes\"],\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Cameras\",\"memberPath\":[\"Cameras\"],\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    /// Synthesize a post-generator game assembly whose one script carries the three
    /// reference-element list categories -- <c>List&lt;AssetRef&lt;NodeAsset&gt;&gt;</c>
    /// (tag 17), <c>List&lt;Node&gt;</c> (tag 18), and <c>List&lt;Camera3D&gt;</c>
    /// (tag 18) -- each with a constructor initializer, an Add + indexer-read in Tick,
    /// and a whole-list reassignment in Replace, plus the baked manifest naming them
    /// under dynamicFields as dynamic lists (kind 2).
    private static string BuildTier4RefListFixtureAssembly()
    {
        var dir = Path.Combine(Path.GetTempPath(), "acacia-weaver-tier4-reflist-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);

        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var engineModule = engine.MainModule;

        var scriptBaseDefinition = engineModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBase = module.ImportReference(scriptBaseDefinition);
        var scriptBaseCtor = module.ImportReference(
            scriptBaseDefinition.Methods.Single(m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));

        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedRefListScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            scriptBase);
        module.Types.Add(script);

        var nodeType = module.ImportReference(engineModule.GetType("Acacia.Engine.Node"));
        var cameraType = module.ImportReference(engineModule.GetType("Acacia.Engine.Camera3D"));
        var assetRefInstance = new GenericInstanceType(
            module.ImportReference(engineModule.GetType("Acacia.Engine.AssetRef`1")));
        assetRefInstance.GenericArguments.Add(
            module.ImportReference(engineModule.GetType("Acacia.Engine.NodeAsset")));

        // The open BCL List<T> definition, imported once; its members are rebound onto
        // each closed element instance so their T-typed signatures resolve.
        var listOpenDef = module.ImportReference(typeof(List<>)).Resolve();
        var listCtorOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));
        var listAddOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "Add" && m.Parameters.Count == 1));
        var listGetItemOpen = module.ImportReference(listOpenDef.Methods.Single(
            m => m.Name == "get_Item" && m.Parameters.Count == 1));

        (FieldDefinition Field, GenericInstanceType ListType, TypeReference Element, bool IsStruct) MakeField(
            string fieldName, TypeReference element, bool isStruct)
        {
            var listType = new GenericInstanceType(module.ImportReference(listOpenDef));
            listType.GenericArguments.Add(element);
            var field = new FieldDefinition(fieldName, FieldAttributes.Public, listType);
            script.Fields.Add(field);
            return (field, listType, element, isStruct);
        }

        var assets = MakeField("Assets", assetRefInstance, isStruct: true);
        var nodes = MakeField("Nodes", nodeType, isStruct: false);
        var cameras = MakeField("Cameras", cameraType, isStruct: false);
        var all = new[] { assets, nodes, cameras };

        // Constructor: `Field = new List<T>();` per field, store-before-base-call.
        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ctorIl = ctor.Body.GetILProcessor();
        foreach (var f in all)
        {
            ctorIl.Emit(OpCodes.Ldarg_0);
            ctorIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            ctorIl.Emit(OpCodes.Stfld, f.Field);
        }

        ctorIl.Emit(OpCodes.Ldarg_0); ctorIl.Emit(OpCodes.Call, scriptBaseCtor);
        ctorIl.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        // Tick: `Field.Add(<elem>); _ = Field[0];` per field. A struct element pushes a
        // default local; a reference element pushes null.
        var tick = new MethodDefinition("Tick", MethodAttributes.Public, module.TypeSystem.Void);
        tick.Body.InitLocals = true;
        var assetLocal = new VariableDefinition(assetRefInstance);
        tick.Body.Variables.Add(assetLocal);
        var tickIl = tick.Body.GetILProcessor();
        foreach (var f in all)
        {
            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            if (f.IsStruct)
            {
                tickIl.Emit(OpCodes.Ldloca_S, assetLocal);
                tickIl.Emit(OpCodes.Initobj, assetRefInstance);
                tickIl.Emit(OpCodes.Ldloc, assetLocal);
            }
            else
            {
                tickIl.Emit(OpCodes.Ldnull);
            }

            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listAddOpen, f.ListType));

            tickIl.Emit(OpCodes.Ldarg_0);
            tickIl.Emit(OpCodes.Ldfld, f.Field);
            tickIl.Emit(OpCodes.Ldc_I4_0);
            tickIl.Emit(OpCodes.Callvirt, MakeHostInstanceGeneric(listGetItemOpen, f.ListType));
            tickIl.Emit(OpCodes.Pop);
        }

        tickIl.Emit(OpCodes.Ret);
        script.Methods.Add(tick);

        // Replace: whole-list reassignment per field (`Field = new List<T>();`).
        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var replaceIl = replace.Body.GetILProcessor();
        foreach (var f in all)
        {
            replaceIl.Emit(OpCodes.Ldarg_0);
            replaceIl.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(listCtorOpen, f.ListType));
            replaceIl.Emit(OpCodes.Stfld, f.Field);
        }

        replaceIl.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        var json = new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + RefListScriptFqn + "\",\"typeId\":1,\"fixedFields\":[]," +
                "\"dynamicFields\":[" +
                "{\"name\":\"Assets\",\"memberPath\":[\"Assets\"],\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Nodes\",\"memberPath\":[\"Nodes\"],\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Cameras\",\"memberPath\":[\"Cameras\"],\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}",
        };
        manifest.Fields.Add(json);

        WriteSchema4FixtureAssembly(assembly, dll);

        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    // ------------------------------------------------------------------
    // Tier 4.5 — Dictionary<TKey,TValue> and HashSet<T> live views
    // ------------------------------------------------------------------

    private const string CollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedCollectionScript";
    private const string DictionaryOpenTypeFullName = "System.Collections.Generic.Dictionary`2";
    private const string DictionaryEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/Enumerator";
    private const string DictionaryKeyCollectionFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection";
    private const string DictionaryValueCollectionFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection";
    private const string DictionaryKeyEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/KeyCollection/Enumerator";
    private const string DictionaryValueEnumeratorFullName =
        "System.Collections.Generic.Dictionary`2/ValueCollection/Enumerator";
    private const string HashSetOpenTypeFullName = "System.Collections.Generic.HashSet`1";
    private const string HashSetEnumeratorFullName = "System.Collections.Generic.HashSet`1/Enumerator";
    private const string MathCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.SynthesizedMathCollectionScript";
    private const string AggregateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCollectionScript";
    private const string AggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRootScript";
    private const string AggregateAliasMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasMutationScript";
    private const string AggregateIntermediateCollectionScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateIntermediateCollectionScript";
    private const string AggregateStructRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateStructRootScript";
    private const string PrivateCtorAggregateRootScriptFqn =
        "Acacia.Weaver.TestFixtures.PrivateCtorAggregateRootScript";
    private const string AggregateInheritedRootScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateInheritedRootScript";
    private const string AggregateBranchMutationScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateBranchMutationScript";
    private const string AggregateRefEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateRefEscapeScript";
    private const string AggregateByValueEscapeScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateByValueEscapeScript";
    private const string AggregateAliasReturnScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateAliasReturnScript";
    private const string AggregateNestedGenericScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNestedGenericScript";
    private const string AggregateCtorScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateCtorScript";
    private const string AggregateSharedRootBaseScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootBaseScript";
    private const string AggregateSharedRootScriptAFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptA";
    private const string AggregateSharedRootScriptBFqn =
        "Acacia.Weaver.TestFixtures.AggregateSharedRootScriptB";
    private const string AggregateHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateHiddenScript";
    private const string AggregateNonSerializedHiddenScriptFqn =
        "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenScript";

    public enum CollectionFixtureFlaw
    {
        None,
        DictionaryLdflda,
        SetLdflda,
        ConcreteDictionarySink,
        ConcreteProjectionSink,
        CollectionsMarshal,
        CustomComparer,
        UnsupportedMember,
        ObjectSink,
        ReferenceEqualsNull,
        GetType,
        SetObjectSink,
        MixedProjectionProducer,
        MixedDictionaryEnumeratorProducer,
        MixedSetEnumeratorProducer,
        MixedCompoundDictionaryLocal,
        CompoundDictionaryLocalAddress,
    }

    [Fact]
    public void Tier45_weave_rewrites_dictionary_and_set_fields_to_live_views()
    {
        var dll = BuildTier45CollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(CollectionScriptFqn);
        Assert.NotNull(type);
        Assert.DoesNotContain(type.Fields, f => f.Name is "Lookup" or "Names" or "Seen");
        Assert.Single(type.Fields, f => f.Name == "<Lookup>k__DictionaryShimCache");
        Assert.Single(type.Fields, f => f.Name == "<Names>k__DictionaryShimCache");
        Assert.Single(type.Fields, f => f.Name == "<Seen>k__HashSetShimCache");
        Assert.DoesNotContain(type.Fields, f =>
            f.Name is "AssetLookup" or "NodeLookup" or "CameraLookup" or
                "AssetSet" or "NodeSet" or "CameraSet");

        var dictionaryGetter = Assert.Single(
            type.Methods, m => m.Name == "<Lookup>k__DictionaryShim");
        var dictionarySetAll = Assert.Single(
            type.Methods, m => m.Name == "<Lookup>k__DictionarySetAll");
        var setGetter = Assert.Single(type.Methods, m => m.Name == "<Seen>k__HashSetShim");
        var setSetAll = Assert.Single(type.Methods, m => m.Name == "<Seen>k__HashSetSetAll");
        Assert.Equal(1, CountCalls(dictionaryGetter.Body.Instructions, "CreateDictionaryShim"));
        Assert.Equal(1, CountCalls(dictionarySetAll.Body.Instructions, "WriteWholeDictionaryValue"));
        Assert.Equal(1, CountCalls(setGetter.Body.Instructions, "CreateHashSetShim"));
        Assert.Equal(1, CountCalls(setSetAll.Body.Instructions, "WriteWholeHashSetValue"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<AssetLookup>k__DictionaryShim").Body.Instructions,
            "CreateAssetRefDictionaryShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<NodeLookup>k__DictionaryShim").Body.Instructions,
            "CreateNodeRefDictionaryShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<CameraLookup>k__DictionaryShim").Body.Instructions,
            "CreateComponentRefDictionaryShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<AssetSet>k__HashSetShim").Body.Instructions,
            "CreateAssetRefHashSetShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<NodeSet>k__HashSetShim").Body.Instructions,
            "CreateNodeRefHashSetShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<CameraSet>k__HashSetShim").Body.Instructions,
            "CreateComponentRefHashSetShim"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<AssetLookup>k__DictionarySetAll").Body.Instructions,
            "WriteWholeDictionaryAssetRefs"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<NodeLookup>k__DictionarySetAll").Body.Instructions,
            "WriteWholeDictionaryNodeRefs"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<CameraLookup>k__DictionarySetAll").Body.Instructions,
            "WriteWholeDictionaryComponentRefs"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<AssetSet>k__HashSetSetAll").Body.Instructions,
            "WriteWholeHashSetAssetRefs"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<NodeSet>k__HashSetSetAll").Body.Instructions,
            "WriteWholeHashSetNodeRefs"));
        Assert.Equal(1, CountCalls(
            type.Methods.Single(m => m.Name == "<CameraSet>k__HashSetSetAll").Body.Instructions,
            "WriteWholeHashSetComponentRefs"));

        var exercise = type.Methods.Single(m => m.Name == "Exercise");
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is MethodReference method &&
            method.DeclaringType.Resolve()?.FullName is
                DictionaryOpenTypeFullName or DictionaryEnumeratorFullName or
                DictionaryKeyCollectionFullName or DictionaryValueCollectionFullName or
                DictionaryKeyEnumeratorFullName or DictionaryValueEnumeratorFullName or
                HashSetOpenTypeFullName or HashSetEnumeratorFullName);

        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName ==
                "Acacia.Engine.AcaciaScriptDictionary`2/Enumerator");
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName ==
                "Acacia.Engine.AcaciaScriptDictionary`2/KeyCollection/Enumerator");
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName ==
                "Acacia.Engine.AcaciaScriptDictionary`2/ValueCollection/Enumerator");
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName ==
                "Acacia.Engine.AcaciaScriptDictionary`2/KeyCollection");
        Assert.Contains(exercise.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName ==
                "Acacia.Engine.AcaciaScriptHashSet`1/Enumerator");

        var table = Assert.Single(
            type.CustomAttributes,
            a => a.AttributeType.FullName == "Acacia.Engine.AcaciaWovenFieldsAttribute");
        string encoded = Assert.IsType<string>(table.ConstructorArguments[0].Value);
        Assert.Contains("Lookup:0:0:242", encoded);
        Assert.Contains("Names:0:0:242", encoded);
        Assert.Contains("Seen:0:0:243", encoded);
    }

    [Fact]
    public void Tier46_weave_rewrites_dictionary_compound_indexers()
    {
        var dll = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(CollectionScriptFqn);
        var spilled = type.Methods.Single(m => m.Name == "DictionaryCompoundSpill");
        Assert.Contains(spilled.Body.Variables, variable =>
            variable.VariableType.Resolve()?.FullName == "Acacia.Engine.AcaciaScriptDictionary`2");

        foreach (string methodName in new[]
                 { "DictionaryCompoundSpill", "DictionaryPrefixIncrement", "DictionaryPostfixIncrement" })
        {
            var method = type.Methods.Single(m => m.Name == methodName);
            Assert.DoesNotContain(method.Body.Instructions, instruction =>
                instruction.Operand is MethodReference reference &&
                reference.DeclaringType.Resolve()?.FullName == DictionaryOpenTypeFullName);
            Assert.Equal(1, CountCalls(method.Body.Instructions, "<Names>k__DictionaryShim"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "get_Item"));
            Assert.Equal(1, CountCalls(method.Body.Instructions, "set_Item"));
        }
    }

    [Fact]
    public void Tier45_woven_dictionary_and_set_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        var unwoven = BuildTier45CollectionFixtureAssembly();
        var woven = BuildTier45CollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        var introduced = RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)).ToList();
        Assert.Empty(introduced);
    }

    [Fact]
    public void Tier46_compound_indexer_rewrites_are_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        var listUnwoven = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None, stringElement: false, withCompoundIndexers: true);
        var listWoven = BuildTier4ListFixtureAssembly(
            ListFixtureFlaw.None, stringElement: false, withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(listWoven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, listWoven).Except(RunIlVerify(ilverify, listUnwoven)));

        var dictionaryUnwoven = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        var dictionaryWoven = BuildTier45CollectionFixtureAssembly(withCompoundIndexers: true);
        Weaver.Run(new WeaveOptions(dictionaryWoven, ReferencePaths));
        Assert.Empty(
            RunIlVerify(ilverify, dictionaryWoven).Except(RunIlVerify(ilverify, dictionaryUnwoven)));
    }

    [Fact]
    public void Tier45_dictionary_manifest_requires_explicit_key_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(omitDictionaryKeyTag: true);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("missing required property 'keyTag'", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_requires_explicit_element_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(omitSetElementTag: true);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("missing required property 'elementTag'", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_undefined_key_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryKeyTag: 23);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported key tag 23", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_value_tag_holes()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryValueTag: 23);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported value tag 23", error.Message);
    }

    [Fact]
    public void Tier45_dictionary_manifest_rejects_value_type_skew()
    {
        var dll = BuildTier45CollectionFixtureAssembly(dictionaryValueTag: 1);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled value type 'System.String'", error.Message);
        Assert.Contains("maps to tag 13", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_rejects_undefined_element_tag()
    {
        var dll = BuildTier45CollectionFixtureAssembly(setElementTag: 23);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("unsupported element tag 23", error.Message);
    }

    [Fact]
    public void Tier45_set_manifest_rejects_element_type_skew()
    {
        var dll = BuildTier45CollectionFixtureAssembly(setElementTag: 13);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("compiled element type 'System.Int32'", error.Message);
        Assert.Contains("maps to tag 1", error.Message);
    }

    [Fact]
    public void Tier47_weaves_math_struct_collection_tags_through_value_forwarders_and_shims()
    {
        var dll = BuildTier47MathCollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        var type = woven.MainModule.GetType(MathCollectionScriptFqn);
        Assert.NotNull(type);
        Assert.DoesNotContain(type.Fields, field =>
            field.Name is "V2Array" or "V3List" or "V4ToQuaternion" or "QuaternionSet");

        var arrayGet = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArrayGet");
        var arraySet = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArraySet");
        var arrayLength = Assert.Single(type.Methods, method => method.Name == "<V2Array>k__ArrayLen");
        var arraySetAll = Assert.Single(
            type.Methods, method => method.Name == "<V2Array>k__ArraySetAll");
        Assert.Equal(1, CountCalls(arrayGet.Body.Instructions, "ReadArrayElementValue"));
        Assert.Equal(1, CountCalls(arraySet.Body.Instructions, "WriteArrayElementValue"));
        Assert.Equal(1, CountCalls(arrayLength.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(1, CountCalls(arraySetAll.Body.Instructions, "WriteArrayValue"));
        Assert.Equal("System.Numerics.Vector2", arrayGet.ReturnType.FullName);
        Assert.Equal("System.Numerics.Vector2", arraySet.Parameters[1].ParameterType.FullName);
        Assert.True(HasLdcI4(arrayGet.Body.Instructions, 8));
        Assert.True(HasLdcI4(arraySet.Body.Instructions, 8));

        var listShim = Assert.Single(type.Methods, method => method.Name == "<V3List>k__ListShim");
        var listSetAll = Assert.Single(
            type.Methods, method => method.Name == "<V3List>k__ListSetAll");
        Assert.Single(type.Fields, field => field.Name == "<V3List>k__ListShimCache");
        Assert.Equal(1, CountCalls(listShim.Body.Instructions, "CreateListShim"));
        Assert.Equal(1, CountCalls(listSetAll.Body.Instructions, "WriteWholeListValue"));
        Assert.True(HasLdcI4(listShim.Body.Instructions, 9));
        Assert.True(HasLdcI4(listSetAll.Body.Instructions, 9));
        var listShimType = Assert.IsType<GenericInstanceType>(listShim.ReturnType);
        Assert.Equal("System.Numerics.Vector3", Assert.Single(listShimType.GenericArguments).FullName);

        var dictionaryShim = Assert.Single(
            type.Methods, method => method.Name == "<V4ToQuaternion>k__DictionaryShim");
        var dictionarySetAll = Assert.Single(
            type.Methods, method => method.Name == "<V4ToQuaternion>k__DictionarySetAll");
        Assert.Single(
            type.Fields, field => field.Name == "<V4ToQuaternion>k__DictionaryShimCache");
        Assert.Equal(1, CountCalls(dictionaryShim.Body.Instructions, "CreateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            dictionarySetAll.Body.Instructions, "WriteWholeDictionaryValue"));
        Assert.True(HasLdcI4(dictionaryShim.Body.Instructions, 10));
        Assert.True(HasLdcI4(dictionaryShim.Body.Instructions, 11));
        Assert.True(HasLdcI4(dictionarySetAll.Body.Instructions, 10));
        Assert.True(HasLdcI4(dictionarySetAll.Body.Instructions, 11));
        var dictionaryShimType = Assert.IsType<GenericInstanceType>(dictionaryShim.ReturnType);
        Assert.Equal("System.Numerics.Vector4", dictionaryShimType.GenericArguments[0].FullName);
        Assert.Equal("System.Numerics.Quaternion", dictionaryShimType.GenericArguments[1].FullName);

        var setShim = Assert.Single(
            type.Methods, method => method.Name == "<QuaternionSet>k__HashSetShim");
        var setSetAll = Assert.Single(
            type.Methods, method => method.Name == "<QuaternionSet>k__HashSetSetAll");
        Assert.Single(type.Fields, field => field.Name == "<QuaternionSet>k__HashSetShimCache");
        Assert.Equal(1, CountCalls(setShim.Body.Instructions, "CreateHashSetShim"));
        Assert.Equal(1, CountCalls(setSetAll.Body.Instructions, "WriteWholeHashSetValue"));
        Assert.True(HasLdcI4(setShim.Body.Instructions, 11));
        Assert.True(HasLdcI4(setSetAll.Body.Instructions, 11));
        var setShimType = Assert.IsType<GenericInstanceType>(setShim.ReturnType);
        Assert.Equal("System.Numerics.Quaternion", Assert.Single(setShimType.GenericArguments).FullName);

        var exercise = type.Methods.Single(method => method.Name == "Exercise");
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArrayGet"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArraySet"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V2Array>k__ArrayLen"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V3List>k__ListShim"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<V4ToQuaternion>k__DictionaryShim"));
        Assert.Equal(1, CountCalls(exercise.Body.Instructions, "<QuaternionSet>k__HashSetShim"));
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is MethodReference method &&
            method.DeclaringType.Resolve()?.FullName is
                "System.Collections.Generic.List`1" or
                DictionaryOpenTypeFullName or HashSetOpenTypeFullName);

        var replace = type.Methods.Single(method => method.Name == "Replace");
        Assert.DoesNotContain(replace.Body.Instructions, instruction => instruction.OpCode == OpCodes.Stfld);
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V2Array>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V3List>k__ListSetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<V4ToQuaternion>k__DictionarySetAll"));
        Assert.Equal(1, CountCalls(replace.Body.Instructions, "<QuaternionSet>k__HashSetSetAll"));
    }

    [Theory]
    [InlineData("array", 9, "V2Array", "System.Numerics.Vector2", 8)]
    [InlineData("list", 10, "V3List", "System.Numerics.Vector3", 9)]
    [InlineData("dictionary-key", 9, "V4ToQuaternion", "System.Numerics.Vector4", 10)]
    [InlineData("dictionary-value", 10, "V4ToQuaternion", "System.Numerics.Quaternion", 11)]
    [InlineData("set", 8, "QuaternionSet", "System.Numerics.Quaternion", 11)]
    public void Tier47_math_struct_collection_manifest_rejects_type_tag_skew(
        string target, byte wrongTag, string fieldName, string compiledType, byte actualTag)
    {
        var dll = target switch
        {
            "array" => BuildTier47MathCollectionFixtureAssembly(arrayElementTag: wrongTag),
            "list" => BuildTier47MathCollectionFixtureAssembly(listElementTag: wrongTag),
            "dictionary-key" => BuildTier47MathCollectionFixtureAssembly(dictionaryKeyTag: wrongTag),
            "dictionary-value" => BuildTier47MathCollectionFixtureAssembly(dictionaryValueTag: wrongTag),
            "set" => BuildTier47MathCollectionFixtureAssembly(setElementTag: wrongTag),
            _ => throw new ArgumentOutOfRangeException(nameof(target), target, null),
        };

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        string role = target switch
        {
            "dictionary-key" => "key",
            "dictionary-value" => "value",
            _ => "element",
        };
        Assert.Contains(fieldName, error.Message);
        Assert.Contains($"compiled {role} type '{compiledType}'", error.Message);
        Assert.Contains($"maps to tag {actualTag}", error.Message);
    }

    [Fact]
    public void Tier47_woven_math_struct_collection_fixture_is_ilverify_clean()
    {
        var ilverify = FindIlVerify();
        if (ilverify is null)
        {
            Console.WriteLine("ilverify not found on PATH or ~/.dotnet/tools; skipping ILVerify gate.");
            return;
        }

        var unwoven = BuildTier47MathCollectionFixtureAssembly();
        var woven = BuildTier47MathCollectionFixtureAssembly();
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));

        Assert.Empty(RunIlVerify(ilverify, unwoven));
        Assert.Empty(RunIlVerify(ilverify, woven));
    }

    [Fact]
    public void Schema4_real_compiler_aggregate_collection_roles_generate_canonical_codecs()
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateCollectionScriptFqn);
        Assert.DoesNotContain(script.Fields, field =>
            field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "NodesByKey" or
                "NodesById" or "Keys");

        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Values>k__ArrayGet").Body.Instructions,
            "ReadAggregateArrayElement"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Values>k__ArraySet").Body.Instructions,
            "WriteAggregateArrayElement"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Items>k__ListShim").Body.Instructions,
            "CreateAggregateListShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<ByKey>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<ByValue>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<NodesByKey>k__DictionaryShim").Body.Instructions,
            "CreateAggregateDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<NodesById>k__DictionaryShim").Body.Instructions,
            "CreateNodeRefDictionaryShim"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "<Keys>k__HashSetShim").Body.Instructions,
            "CreateAggregateHashSetShim"));

        MethodDefinition[] codecs = script.Methods.Where(method =>
            method.Name.Contains("AggregateEncode", StringComparison.Ordinal) ||
            method.Name.Contains("AggregateDecode", StringComparison.Ordinal)).ToArray();
        Assert.Equal(12, codecs.Length);
        Assert.All(codecs, method => Assert.True(method.IsStatic));
        Assert.All(codecs.Where(method => method.Name.Contains("Encode", StringComparison.Ordinal)),
            method => Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateWrite")));
        Assert.All(codecs.Where(method => method.Name.Contains("Decode", StringComparison.Ordinal)),
            method => Assert.Equal(1, CountCalls(method.Body.Instructions, "BeginAggregateRead")));

        TypeDefinition key = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateKey");
        FieldDefinition weight = key.Fields.Single(field => field.Name == "_weight");
        Assert.True(weight.IsPrivate);
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateGet");
        Assert.Contains(key.Methods, method => method.Name == "<_weight>k__AcaciaAggregateSet");

        MethodDefinition exercise = script.Methods.Single(method => method.Name == "Exercise");
        Assert.DoesNotContain(exercise.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field &&
            field.Name is "Values" or "Items" or "ByKey" or "ByValue" or "Keys");
        MethodDefinition mixed = script.Methods.Single(method => method.Name == "ExerciseMixed");
        Assert.DoesNotContain(mixed.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field &&
            field.Name is "NodesByKey" or "NodesById");
    }

    [Theory]
    [InlineData("missing", "elementLayout is empty")]
    [InlineData("path", "names missing instance field")]
    [InlineData("tag", "compiled type 'System.Int32' maps to tag 1")]
    public void Schema4_aggregate_collection_layout_skew_is_rejected(
        string flaw, string expected)
    {
        var dll = StageAggregateCompilerFixture(AggregateCollectionManifest(flaw));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Schema4_aggregate_collection_rejects_nonserializable_intermediate_node()
    {
        var dll = StageAggregateCompilerFixture(AggregateIntermediateCollectionManifest());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("non-[Serializable] intermediate aggregate", error.Message);
        Assert.Contains("Nested", error.Message);
    }

    [Fact]
    public void Schema4_real_compiler_aggregate_root_is_fresh_by_value_and_rewrites_deep_mutations()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Settings");
        PropertyDefinition property = Assert.Single(script.Properties, property => property.Name == "Settings");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        MethodDefinition getter = property.GetMethod;
        MethodDefinition setter = property.SetMethod;
        Assert.True(CountCallsContaining(getter.Body.Instructions, "AggregateLeafGet") >= 3);
        Assert.Equal(1, CountCallsContaining(getter.Body.Instructions, "AggregateArraySnapshot"));
        Assert.True(CountCallsContaining(getter.Body.Instructions, "AggregateCollectionSnapshot") >= 3);
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(5, CountCalls(setter.Body.Instructions, "StageValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageArrayValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageListStrings"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageDictionaryValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageHashSetValue"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "CommitAggregateRootWrite"));
        Assert.Equal(0, CountCallsContaining(setter.Body.Instructions, "AggregateLeafSet"));
        Assert.Equal(0, CountCallsContaining(setter.Body.Instructions, "SetAll"));
        Assert.Contains(setter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Throw);

        MethodDefinition deepStore = script.Methods.Single(method => method.Name == "DeepStore");
        Assert.Equal(3, CountCalls(deepStore.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(deepStore.Body.Instructions, "set_Settings"));
        Assert.Equal(3, CountCallsContaining(
            deepStore.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(deepStore.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(deepStore.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings");

        MethodDefinition compound = script.Methods.Single(method => method.Name == "Compound");
        Assert.Equal(2, CountCalls(compound.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(compound.Body.Instructions, "set_Settings"));
        Assert.Equal(2, CountCallsContaining(
            compound.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(compound.Body.Instructions, "AggregateLeafSet"));
        Assert.DoesNotContain(compound.Body.Instructions, instruction =>
            instruction.Operand is FieldReference field && field.Name == "Settings");

        MethodDefinition mutateCollections = script.Methods.Single(
            method => method.Name == "MutateCollections");
        Assert.Equal(4, CountCalls(mutateCollections.Body.Instructions, "get_Settings"));
        Assert.Equal(0, CountCalls(mutateCollections.Body.Instructions, "set_Settings"));
        Assert.Equal(4, CountCallsContaining(
            mutateCollections.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Samples>k__ArraySetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Labels>k__ListSetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Names>k__DictionarySetAll"));
        Assert.Equal(0, CountCalls(
            mutateCollections.Body.Instructions, "<Settings.Seen>k__HashSetSetAll"));
        MethodDefinition[] snapshots = script.Methods.Where(method =>
            method.Name.Contains("AggregateArraySnapshot", StringComparison.Ordinal) ||
            method.Name.Contains("AggregateCollectionSnapshot", StringComparison.Ordinal)).ToArray();
        Assert.Equal(4, snapshots.Length);
        Assert.All(snapshots, method =>
            Assert.Equal(1, CountCalls(method.Body.Instructions, "IsDynamicCollectionNull")));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newarr);
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.List`1", StringComparison.Ordinal));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.Dictionary`2", StringComparison.Ordinal));
        Assert.Contains(snapshots.SelectMany(method => method.Body.Instructions), instruction =>
            instruction.OpCode == OpCodes.Newobj && instruction.Operand is MethodReference constructor &&
            constructor.DeclaringType.FullName.StartsWith(
                "System.Collections.Generic.HashSet`1", StringComparison.Ordinal));

        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Snapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "LocalSnapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "HasSettings").Body.Instructions,
            "get_Settings"));
        MethodDefinition mutatingGetter = script.Methods.Single(
            method => method.Name == "ReadMutatingGetter");
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(mutatingGetter.Body.Instructions, "set_Settings"));
        MethodDefinition copyModifyWriteback = script.Methods.Single(
            method => method.Name == "CopyModifyWriteback");
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(copyModifyWriteback.Body.Instructions, "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Replace").Body.Instructions,
            "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "ReplaceNull").Body.Instructions,
            "set_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "ReplaceSubtype").Body.Instructions,
            "set_Settings"));

        TypeDefinition root = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateRoot");
        Assert.True(root.Fields.Single(field => field.Name == "_secret").IsPrivate);
        Assert.Contains(root.Methods, method => method.Name == "<_secret>k__AcaciaAggregateGet");
        Assert.Contains(root.Methods, method => method.Name == "<Acacia>k__AggregateCreate");
        TypeDefinition box = woven.MainModule.GetType("Acacia.Weaver.TestFixtures.AggregateBox`1");
        Assert.True(box.Fields.Single(field => field.Name == "_value").IsPrivate);
        Assert.Contains(box.Methods, method => method.Name == "<_value>k__AcaciaAggregateSet");
    }

    [Fact]
    public void Schema4_real_compiler_aggregate_root_is_ilverify_clean()
    {
        string? ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }
        var unwoven = StageAggregateCompilerFixture(AggregateRootManifest());
        var woven = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(woven, ReferencePaths));
        Assert.Empty(RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)));
    }

    [Fact]
    public void Schema4_aggregate_class_local_alias_mutation_is_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateAliasMutationScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("managed address escapes into a byref local", error.Message);
        Assert.Contains("MutateLocalAlias", error.Message);
    }

    [Fact]
    public void Schema4_aggregate_reference_passed_by_value_is_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateByValueEscapeScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("LoseRootMutation", error.Message);
        Assert.Contains("LoseListMutation", error.Message);
        Assert.Contains("passed as ref/out/in parameter", error.Message);
    }

    [Fact]
    public void Schema4_aggregate_alias_return_calls_are_rejected_loudly()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateRootManifest(AggregateAliasReturnScriptFqn));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("returns a mutable aggregate alias", error.Message);
        Assert.Contains("MutateItemsView", error.Message);
        Assert.Contains("MutateChildView", error.Message);
        Assert.Contains("MutateRef", error.Message);
        Assert.Contains("MutateItemsMethod", error.Message);
        Assert.Contains("MutateChildMethod", error.Message);
        Assert.Contains("MutateObjectCast", error.Message);
        Assert.Contains("MutateInterface", error.Message);
        Assert.Contains("MutateBase", error.Message);
        Assert.Contains("MutateWrapper", error.Message);
        Assert.Contains("MutateNullableWrapper", error.Message);
        Assert.Contains("MutateGenericWrapper", error.Message);
        Assert.Contains("MutateGenericMethodWrapper", error.Message);
        Assert.Contains("MutateNullableGenericMethodWrapper", error.Message);
    }

    [Theory]
    [InlineData("name", "requires name to equal its exact memberPath")]
    [InlineData("value_kind", "compiled type")]
    [InlineData("orphan", "stale or unreachable memberPath")]
    public void Schema4_aggregate_manifest_forgery_is_rejected(
        string flaw, string expected)
    {
        string manifest = AggregateRootManifest();
        manifest = flaw switch
        {
            "name" => manifest.Replace(
                "\"name\":\"Settings.Nested.Number\"",
                "\"name\":\"Settings.Nested.Stale\"",
                StringComparison.Ordinal),
            "value_kind" => manifest.Replace(
                "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\",\"isValueType\":true",
                "\"typeName\":\"ignored.diagnostic.name\",\"isValueType\":false",
                StringComparison.Ordinal),
            "orphan" => manifest.Replace(
                "\"aggregateFields\":[",
                "\"aggregateFields\":[{\"name\":\"Settings.Ghost\"," +
                "\"memberPath\":[\"Settings\",\"Ghost\"]," +
                "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateRoot\"," +
                "\"isValueType\":false},",
                StringComparison.Ordinal),
            _ => throw new InvalidOperationException(flaw),
        };
        var dll = StageAggregateCompilerFixture(manifest);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Schema4_aggregate_root_rejects_nonserializable_intermediate_node()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        using (var assembly = AssemblyDefinition.ReadAssembly(
                   dll,
                   new ReaderParameters { InMemory = true }))
        {
            TypeDefinition nested = assembly.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.AggregateNestedValue");
            nested.Attributes &= ~TypeAttributes.Serializable;
            WriteSchema4FixtureAssembly(assembly, dll);
        }

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("non-[Serializable]", error.Message);
        Assert.Contains("Settings.Nested", error.Message);
    }

    [Fact]
    public void Schema4_real_compiler_struct_aggregate_root_is_rewritten_by_value()
    {
        var dll = StageAggregateCompilerFixture(AggregateStructRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateStructRootScriptFqn);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Settings");
        PropertyDefinition property = Assert.Single(
            script.Properties, property => property.Name == "Settings");
        Assert.NotNull(property.GetMethod);
        Assert.NotNull(property.SetMethod);

        MethodDefinition mutate = script.Methods.Single(method => method.Name == "Mutate");
        Assert.Equal(3, CountCalls(mutate.Body.Instructions, "get_Settings"));
        Assert.Equal(1, CountCalls(mutate.Body.Instructions, "set_Settings"));
        Assert.Equal(2, CountCallsContaining(
            mutate.Body.Instructions, "AggregateAtomicWriteback"));
        Assert.Equal(0, CountCallsContaining(mutate.Body.Instructions, "AggregateLeafSet"));
        Assert.Equal(0, CountCalls(
            mutate.Body.Instructions, "<Settings.Samples>k__ArraySetAll"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Snapshot").Body.Instructions,
            "get_Settings"));
        Assert.Equal(1, CountCalls(
            script.Methods.Single(method => method.Name == "Replace").Body.Instructions,
            "set_Settings"));
    }

    [Fact]
    public void Schema4_aggregate_class_default_uses_private_constructor_and_keeps_nonserialized_state()
    {
        var dll = StageAggregateCompilerFixture(PrivateCtorAggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition root = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.PrivateCtorAggregateRoot");
        MethodDefinition factory = root.Methods.Single(
            method => method.Name == "<Acacia>k__AggregateCreate");
        MethodReference constructor = Assert.IsAssignableFrom<MethodReference>(
            factory.Body.Instructions.Single(instruction => instruction.OpCode == OpCodes.Newobj).Operand);
        Assert.True(constructor.Resolve().IsPrivate);
        Assert.Contains(root.Fields, field => field.Name == "Sentinel" && field.IsNotSerialized);
        Assert.DoesNotContain(root.Methods, method =>
            method.Name.Contains("Sentinel", StringComparison.Ordinal) &&
            method.Name.Contains("AcaciaAggregate", StringComparison.Ordinal));

        TypeDefinition script = woven.MainModule.GetType(PrivateCtorAggregateRootScriptFqn);
        PropertyDefinition property = script.Properties.Single(property => property.Name == "Settings");
        Assert.Equal(1, CountCalls(property.GetMethod.Body.Instructions, factory.Name));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, factory.Name));
    }

    [Fact]
    public void Schema4_aggregate_root_reads_same_assembly_serializable_base_fields_privately()
    {
        var dll = StageAggregateCompilerFixture(AggregateInheritedRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateBase`1");
        Assert.True(baseType.Fields.Single(field => field.Name == "_baseValue").IsPrivate);
        Assert.Contains(baseType.Methods, method => method.Name == "<_baseValue>k__AcaciaAggregateGet");
        Assert.Contains(baseType.Methods, method => method.Name == "<_baseValue>k__AcaciaAggregateSet");

        TypeDefinition script = woven.MainModule.GetType(AggregateInheritedRootScriptFqn);
        PropertyDefinition property = script.Properties.Single(property => property.Name == "Settings");
        Assert.Equal(2, CountCallsContaining(property.GetMethod.Body.Instructions, "AggregateLeafGet"));
    }

    [Fact]
    public void Schema4_struct_private_ctor_and_inherited_aggregate_roots_are_ilverify_clean()
    {
        string? ilverify = FindIlVerify();
        if (ilverify is null)
        {
            return;
        }

        foreach (string manifest in new[]
                 {
                     AggregateStructRootManifest(),
                     PrivateCtorAggregateRootManifest(),
                     AggregateInheritedRootManifest(),
                     AggregateNestedGenericManifest("diagnostic-only"),
                     AggregateCtorManifest(),
                     AggregateSharedRootManifest(incompatible: false),
                 })
        {
            var unwoven = StageAggregateCompilerFixture(manifest);
            var woven = StageAggregateCompilerFixture(manifest);
            Weaver.Run(new WeaveOptions(woven, ReferencePaths));
            Assert.Empty(RunIlVerify(ilverify, woven).Except(RunIlVerify(ilverify, unwoven)));
        }
    }

    [Theory]
    [InlineData(AggregateBranchMutationScriptFqn, "cannot be woven safely")]
    [InlineData(AggregateRefEscapeScriptFqn, "returned by reference")]
    public void Schema4_aggregate_branch_and_ref_escape_are_rejected_loudly(
        string fullName, string expected)
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest(fullName));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Schema4_nested_closed_generic_member_path_is_authoritative()
    {
        var dll = StageAggregateCompilerFixture(AggregateNestedGenericManifest(
            "diagnostic-only<not-the-compiled-nested-type>"));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateNestedGenericScriptFqn);
        PropertyDefinition property = Assert.Single(
            script.Properties, candidate => candidate.Name == "Settings");
        MethodReference[] accessors = property.GetMethod.Body.Instructions
            .Concat(property.SetMethod.Body.Instructions)
            .Where(instruction => instruction.Operand is MethodReference method &&
                                  method.Name.Contains("AcaciaAggregate", StringComparison.Ordinal))
            .Select(instruction => (MethodReference)instruction.Operand)
            .ToArray();
        Assert.Contains(accessors, method =>
            method.Name == "<_outer>k__AcaciaAggregateGet" &&
            method.DeclaringType is GenericInstanceType);
        Assert.Contains(accessors, method =>
            method.Name == "<_inner>k__AcaciaAggregateSet" &&
            method.DeclaringType is GenericInstanceType);
        MethodReference outerGetter = Assert.Single(accessors, method =>
            method.Name == "<_outer>k__AcaciaAggregateGet");
        MethodReference innerSetter = Assert.Single(accessors, method =>
            method.Name == "<_inner>k__AcaciaAggregateSet");
        GenericParameter outerReturn = Assert.IsType<GenericParameter>(outerGetter.ReturnType);
        GenericParameter innerArgument = Assert.IsType<GenericParameter>(
            Assert.Single(innerSetter.Parameters).ParameterType);
        Assert.Equal(GenericParameterType.Type, outerReturn.Type);
        Assert.Equal(GenericParameterType.Type, innerArgument.Type);
        Assert.All(accessors, method => Assert.DoesNotContain(
            "diagnostic-only", method.DeclaringType.FullName, StringComparison.Ordinal));

        var loadContext = new AssemblyLoadContext(
            "acacia-nested-generic-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type openNested = Assert.Single(runtimeAssembly.GetTypes(), type =>
                type.Name == "Inner`1" &&
                type.DeclaringType?.Name == "AggregateGenericOuter`1");
            Type[] genericArguments = openNested.GetGenericArguments();
            Assert.Equal(2, genericArguments.Length);
            Type closedNested = openNested.MakeGenericType(typeof(int), typeof(string));
            object instance = Activator.CreateInstance(closedNested)!;
            System.Reflection.MethodInfo outerSetter = closedNested.GetMethod(
                "<_outer>k__AcaciaAggregateSet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo outerRuntimeGetter = closedNested.GetMethod(
                "<_outer>k__AcaciaAggregateGet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo innerRuntimeSetter = closedNested.GetMethod(
                "<_inner>k__AcaciaAggregateSet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            System.Reflection.MethodInfo innerRuntimeGetter = closedNested.GetMethod(
                "<_inner>k__AcaciaAggregateGet",
                System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!;
            outerSetter.Invoke(instance, new object[] { 37 });
            innerRuntimeSetter.Invoke(instance, new object[] { "closed" });
            Assert.Equal(37, outerRuntimeGetter.Invoke(instance, null));
            Assert.Equal("closed", innerRuntimeGetter.Invoke(instance, null));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Schema4_explicit_struct_constructor_is_used_for_every_decode_shape()
    {
        var dll = StageAggregateCompilerFixture(AggregateCtorManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateCtorScriptFqn);
        MethodDefinition topGetter = script.Properties.Single(
            property => property.Name == "Top").GetMethod;
        MethodDefinition nestedGetter = script.Properties.Single(
            property => property.Name == "Root").GetMethod;
        MethodDefinition roleDecode = Assert.Single(script.Methods, method =>
            method.Name.EndsWith("k__AggregateDecode", StringComparison.Ordinal));

        Assert.Contains(topGetter.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.Contains(nestedGetter.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.Contains(roleDecode.Body.Instructions, IsAggregateCtorStateNewobj);
        Assert.DoesNotContain(topGetter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
        Assert.DoesNotContain(nestedGetter.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
        Assert.DoesNotContain(roleDecode.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Initobj &&
            instruction.Operand is TypeReference type &&
            type.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal));
    }

    [Fact]
    public void Schema4_identical_inherited_aggregate_root_plans_are_woven_once()
    {
        var dll = StageAggregateCompilerFixture(AggregateSharedRootManifest(incompatible: false));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseScript = woven.MainModule.GetType(AggregateSharedRootBaseScriptFqn);
        Assert.DoesNotContain(baseScript.Fields, field => field.Name == "Settings");
        PropertyDefinition property = Assert.Single(
            baseScript.Properties, candidate => candidate.Name == "Settings");
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "StageValue"));
        Assert.Equal(1, CountCalls(property.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void Schema4_incompatible_inherited_aggregate_root_plans_are_rejected()
    {
        var dll = StageAggregateCompilerFixture(AggregateSharedRootManifest(incompatible: true));
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("incompatible flattened storage layouts", error.Message);
        Assert.Contains(AggregateSharedRootScriptAFqn, error.Message);
        Assert.Contains(AggregateSharedRootScriptBFqn, error.Message);
    }

    [Fact]
    public void Schema4_hidden_aggregate_hierarchy_field_is_rejected_as_ambiguous()
    {
        var dll = StageAggregateCompilerFixture(AggregateHiddenManifest());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("ambiguous", error.Message);
        Assert.Contains("hide one another", error.Message);
        Assert.Contains("AggregateHiddenDerived", error.Message);
        Assert.Contains("AggregateHiddenBase", error.Message);
    }

    [Fact]
    public void Schema4_nonserialized_hidden_field_does_not_mask_serialized_base_field()
    {
        var dll = StageAggregateCompilerFixture(AggregateHiddenManifest(
            AggregateNonSerializedHiddenScriptFqn,
            "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenDerived"));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition baseType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateHiddenBase");
        TypeDefinition derivedType = woven.MainModule.GetType(
            "Acacia.Weaver.TestFixtures.AggregateNonSerializedHiddenDerived");
        Assert.Contains(baseType.Methods, method =>
            method.Name == "<Value>k__AcaciaAggregateGet");
        Assert.DoesNotContain(derivedType.Methods, method =>
            method.Name == "<Value>k__AcaciaAggregateGet");
        TypeDefinition script = woven.MainModule.GetType(AggregateNonSerializedHiddenScriptFqn);
        Assert.Single(script.Properties, property => property.Name == "Settings");
    }

    [Fact]
    public void Schema5_valid_fixed_rid_contract_weaves_script_accessor_and_reference_shell()
    {
        var dll = StageAggregateCompilerFixture(DirectReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Payload");
        PropertyDefinition scriptProperty = Assert.Single(
            script.Properties,
            property => property.Name == "Payload");
        Assert.Equal(
            1,
            CountCalls(scriptProperty.GetMethod.Body.Instructions, "ReadSerializedReferenceField"));
        Assert.Equal(
            1,
            CountCalls(scriptProperty.SetMethod.Body.Instructions, "WriteSerializedReferenceField"));

        TypeDefinition reference = woven.MainModule.GetType(ReferenceImplementationType);
        Assert.Contains(reference.Interfaces, implementation =>
            implementation.InterfaceType.FullName == "Acacia.Engine.IAcaciaReferenceObject");
        Assert.Contains(reference.Fields, field =>
            field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "BeginPayload"));
        Assert.Contains(reference.Methods, method => method.Name == "ClearAcaciaReferenceScratch");
    }

    [Fact]
    public void Schema5_nested_fixed_rid_uses_one_generalized_aggregate_root_batch()
    {
        var dll = StageAggregateCompilerFixture(NestedFixedReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Holder");
        PropertyDefinition holder = script.Properties.Single(
            property => property.Name == "Holder");
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void Schema5_nested_direct_reference_list_uses_generalized_aggregate_root_batch()
    {
        var dll = StageAggregateCompilerFixture(NestedDirectReferenceListManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "CollectionHolder");
        PropertyDefinition holder = script.Properties.Single(
            property => property.Name == "CollectionHolder");
        Assert.Equal(
            1,
            CountCalls(
                holder.SetMethod.Body.Instructions,
                "StageListSerializedReferences"));
        Assert.Equal(
            1,
            CountCalls(holder.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void Schema5_reference_shell_moves_fixed_scratch_into_exact_native_accessors()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        FieldDefinition countScratch = reference.Fields.Single(field =>
            field.Name == "<Count>k__AcaciaReferenceScratch");
        FieldDefinition nextScratch = reference.Fields.Single(field =>
            field.Name == "<Next>k__AcaciaReferenceScratch");
        Assert.True(countScratch.IsNotSerialized);
        Assert.True(nextScratch.IsNotSerialized);

        PropertyDefinition count = reference.Properties.Single(property => property.Name == "Count");
        Assert.Equal(1, CountCalls(count.GetMethod.Body.Instructions, "ReadFixedValue"));
        Assert.Equal(1, CountCalls(count.SetMethod.Body.Instructions, "WriteFixedValue"));
        PropertyDefinition next = reference.Properties.Single(property => property.Name == "Next");
        Assert.Equal(1, CountCalls(next.GetMethod.Body.Instructions, "ReadReferenceField"));
        Assert.Equal(1, CountCalls(next.SetMethod.Body.Instructions, "WriteReferenceField"));

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedValue"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedReference"));
        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(2, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Contains(constructor.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            ReferenceEquals((instruction.Operand as FieldReference)?.Resolve(), countScratch));
        MethodDefinition readCount = reference.Methods.Single(method => method.Name == "ReadCount");
        Assert.Equal(1, CountCalls(readCount.Body.Instructions, "get_Count"));
        Assert.DoesNotContain(readCount.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Ldfld &&
            ReferenceEquals((instruction.Operand as FieldReference)?.Resolve(), countScratch));
    }

    [Fact]
    public void Schema5_closed_generic_reference_layouts_dispatch_per_construction()
    {
        var dll = StageAggregateCompilerFixture(GenericClosedReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition generic = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1");
            Assert.Single(generic.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(generic.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
            PropertyDefinition value = Assert.Single(
                generic.Properties,
                property => property.Name == "Value");
            Assert.Equal(
                2,
                CountCalls(value.GetMethod.Body.Instructions, "ReadFixedValueBoxed"));
            PropertyDefinition tail = Assert.Single(
                generic.Properties,
                property => property.Name == "Tail");
            Assert.Equal(
                2,
                CountCalls(tail.GetMethod.Body.Instructions, "ReadFixedValue"));
            Assert.True(HasLdcI4(tail.GetMethod.Body.Instructions, 4));
            Assert.True(HasLdcI4(tail.GetMethod.Body.Instructions, 8));
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-generic-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type open = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1",
                throwOnError: true)!;
            AssertGenericCapture(open.MakeGenericType(typeof(int)), 41, 17, 8, 4);
            AssertGenericCapture(open.MakeGenericType(typeof(long)), 43L, 19, 16, 8);
        }
        finally
        {
            loadContext.Unload();
        }

        static void AssertGenericCapture(
            Type type,
            object value,
            int tail,
            int expectedBlobLength,
            int tailOffset)
        {
            object instance = Activator.CreateInstance(type)!;
            type.GetMethod("WriteValue")!.Invoke(instance, new[] { value });
            type.GetMethod("WriteTail")!.Invoke(instance, new object[] { tail });
            Assert.Equal(value, type.GetMethod("ReadValue")!.Invoke(instance, null));
            Assert.Equal(tail, type.GetMethod("ReadTail")!.Invoke(instance, null));

            object captured = CaptureReferenceGraph(instance);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            byte[] fixedBlob = (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
            Assert.Equal(expectedBlobLength, fixedBlob.Length);
            if (value is int intValue)
                Assert.Equal(intValue, BitConverter.ToInt32(fixedBlob, 0));
            else
                Assert.Equal((long)value, BitConverter.ToInt64(fixedBlob, 0));
            Assert.Equal(tail, BitConverter.ToInt32(fixedBlob, tailOffset));

            var attached = (Acacia.Engine.IAcaciaReferenceObject)instance;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            Assert.Equal(Activator.CreateInstance(type.GetGenericArguments()[0]),
                type.GetField(
                    "<Value>k__AcaciaReferenceScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(instance));
            Assert.Equal(0, type.GetField(
                "<Tail>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(instance));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
        }
    }

    [Fact]
    public void Schema5_nested_closed_generic_reference_with_constructed_argument_is_woven()
    {
        var dll = StageAggregateCompilerFixture(NestedGenericReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition nested = woven.MainModule.GetTypes().Single(type =>
                type.Name == "Payload`1" &&
                type.DeclaringType?.Name == "GenericReferenceContainer`1");
            Assert.Single(nested.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(nested.Properties, property => property.Name == "Count");
            Assert.Single(nested.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-nested-generic-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type nestedOpen = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferenceContainer`1+Payload`1",
                throwOnError: true)!;
            Type genericArgument = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.GenericReferencePayload`1",
                throwOnError: true)!.MakeGenericType(typeof(long));
            Type nestedClosed = nestedOpen.MakeGenericType(typeof(int), genericArgument);
            object instance = Activator.CreateInstance(nestedClosed)!;
            object captured = CaptureReferenceGraph(instance);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            byte[] fixedBlob = (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
            Assert.Equal(23, BitConverter.ToInt32(fixedBlob, 0));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Schema5_inherited_reference_state_is_woven_once_and_dispatched_per_concrete_layout()
    {
        var dll = StageAggregateCompilerFixture(InheritedReferenceManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition abstractBase = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceBase");
            TypeDefinition typeA = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceA");
            TypeDefinition typeB = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceB");
            Assert.Single(abstractBase.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(typeA.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(typeB.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseCount");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseTitle");
            Assert.Single(abstractBase.Properties, property => property.Name == "BaseHolder");
            Assert.DoesNotContain(typeA.Properties, property => property.Name == "BaseCount");
            Assert.DoesNotContain(typeB.Properties, property => property.Name == "BaseCount");
            MethodDefinition capture = Assert.Single(abstractBase.Methods, method =>
                method.Name == "CaptureAcaciaReferencePayload");
            Assert.Equal(
                2,
                capture.Body.Instructions.Count(instruction =>
                    instruction.OpCode == OpCodes.Call &&
                    instruction.Operand is MethodReference target &&
                    target.Name.StartsWith("<Capture_", StringComparison.Ordinal)));

            TypeDefinition concreteBase = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase");
            TypeDefinition concreteDerived = woven.MainModule.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived");
            Assert.Single(concreteBase.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.DoesNotContain(concreteDerived.Fields, field =>
                field.Name == "<AcaciaReferenceAttachment>k__AcaciaWeaver");
            Assert.Single(concreteBase.Properties, property => property.Name == "SharedCount");
            Assert.DoesNotContain(concreteDerived.Properties, property =>
                property.Name == "SharedCount");
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-inherited-reference-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type typeA = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceA",
                throwOnError: true)!;
            Type typeB = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.InheritedReferenceB",
                throwOnError: true)!;
            object root = Activator.CreateInstance(typeA)!;
            object child = Activator.CreateInstance(typeB)!;
            typeA.GetMethod("WriteBaseCount")!.Invoke(root, new object[] { 31 });
            typeA.GetMethod("WriteBaseTitle")!.Invoke(root, new object?[] { "root" });
            typeA.GetMethod("AddBaseLink")!.Invoke(root, new[] { child });
            typeA.GetMethod("AddBaseLink")!.Invoke(root, new[] { root });
            typeA.GetMethod("WriteBaseNested")!.Invoke(root, new[] { child });
            Assert.Equal(31, typeA.GetMethod("ReadBaseCount")!.Invoke(root, null));
            Assert.Equal("root", typeA.GetMethod("ReadBaseTitle")!.Invoke(root, null));
            Assert.Same(child, typeA.GetMethod("ReadBaseNested")!.Invoke(root, null));
            Assert.Same(root, typeA.GetMethod("ReadBaseLink")!.Invoke(root, new object[] { 1 }));

            object captured = CaptureReferenceGraph(root);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            byte[] fixedBlob = (byte[])rootNode.GetType()
                .GetProperty("FixedBlob")!.GetValue(rootNode)!;
            Assert.Equal(24, fixedBlob.Length);
            Assert.Equal(31, BitConverter.ToInt32(fixedBlob, 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(fixedBlob, 8));
            Assert.Equal(5, BitConverter.ToInt32(fixedBlob, 16));
            var dynamicFields = (KeyValuePair<string, byte[]>[])rootNode.GetType()
                .GetProperty("DynamicFields")!.GetValue(rootNode)!;
            Dictionary<string, byte[]> payloads = dynamicFields.ToDictionary(
                pair => pair.Key,
                pair => pair.Value,
                StringComparer.Ordinal);
            Assert.Equal(2, BitConverter.ToInt32(payloads["BaseLinks"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["BaseLinks"], 4));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["BaseLinks"], 12));
            Assert.Contains("BaseTitle", payloads.Keys);

            var attached = (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            Type inheritedBase = typeA.BaseType!;
            Assert.Equal(0, inheritedBase.GetField(
                "<BaseCount>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            Assert.Null(inheritedBase.GetField(
                "<BaseTitle>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            Assert.Null(inheritedBase.GetField(
                "<BaseLinks>k__AcaciaReferenceCollectionScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);

            Type concreteBase = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase",
                throwOnError: true)!;
            Type concreteDerived = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived",
                throwOnError: true)!;
            object baseObject = Activator.CreateInstance(concreteBase)!;
            object derivedObject = Activator.CreateInstance(concreteDerived)!;
            concreteBase.GetMethod("WriteSharedCount")!.Invoke(baseObject, new object[] { 47 });
            concreteDerived.GetMethod("WriteSharedCount")!.Invoke(derivedObject, new object[] { 53 });
            byte[] baseBlob = CapturedFixedBlob(baseObject);
            byte[] derivedBlob = CapturedFixedBlob(derivedObject);
            Assert.Equal(4, baseBlob.Length);
            Assert.Equal(47, BitConverter.ToInt32(baseBlob, 0));
            Assert.Equal(16, derivedBlob.Length);
            Assert.Equal(53, BitConverter.ToInt32(derivedBlob, 0));
            Assert.Equal(13L, BitConverter.ToInt64(derivedBlob, 8));
        }
        finally
        {
            loadContext.Unload();
        }

        static byte[] CapturedFixedBlob(object value)
        {
            object captured = CaptureReferenceGraph(value);
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            object node = Assert.Single(nodes.Cast<object>());
            return (byte[])node.GetType().GetProperty("FixedBlob")!.GetValue(node)!;
        }
    }

    [Fact]
    public void Schema5_reference_shell_weaves_direct_rid_collection_views_and_capture()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        string[] memberNames = { "Links", "Items", "Unique", "Named", "ByKey" };
        foreach (string memberName in memberNames)
        {
            Assert.DoesNotContain(reference.Fields, field => field.Name == memberName);
            FieldDefinition scratch = Assert.Single(reference.Fields, field =>
                field.Name == $"<{memberName}>k__AcaciaReferenceCollectionScratch");
            Assert.True(scratch.IsNotSerialized);
        }

        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArrayGet").Body.Instructions,
                "ReadReferenceObjectArrayElement"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArraySet").Body.Instructions,
                "WriteReferenceObjectArrayElement"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArrayLength").Body.Instructions,
                "ReadReferenceObjectArrayLength"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Links>k__ReferenceArraySetAll").Body.Instructions,
                "WriteWholeReferenceObjectArray"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "ReadLink").Body.Instructions,
                "<Links>k__ReferenceArrayGet"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteLink").Body.Instructions,
                "<Links>k__ReferenceArraySet"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "LinkCount").Body.Instructions,
                "<Links>k__ReferenceArrayLength"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteLinks").Body.Instructions,
                "<Links>k__ReferenceArraySetAll"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Items>k__ReferenceListView").Body.Instructions,
                "CreateReferenceObjectListView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Named>k__ReferenceDictionaryView").Body.Instructions,
                "CreateReferenceObjectDictionaryView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Unique>k__ReferenceHashSetView").Body.Instructions,
                "CreateReferenceObjectHashSetView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Items>k__ReferenceListSetAll")
                    .Body.Instructions,
                "WriteReferenceObjectListView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Named>k__ReferenceDictionarySetAll")
                    .Body.Instructions,
                "WriteReferenceObjectDictionaryView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Unique>k__ReferenceHashSetSetAll")
                    .Body.Instructions,
                "WriteReferenceObjectHashSetView"));
        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method => method.Name == "WriteItems")
                    .Body.Instructions,
                "<Items>k__ReferenceListSetAll"));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Equal(5, constructor.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            instruction.Operand is FieldReference field &&
            field.Name.EndsWith(">k__AcaciaReferenceCollectionScratch", StringComparison.Ordinal)));

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectList"));
        Assert.Equal(
            2,
            CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "GetDetachedReferenceObjectHashSet"));

        MethodDefinition aggregateKeyEncoder = reference.Methods.Single(method =>
            method.Name == "<ByKey>k__ReferenceValueEncode");
        Assert.Equal(
            1,
            CountCalls(aggregateKeyEncoder.Body.Instructions, "WriteCollectionValue"));
        Assert.Single(reference.Methods, method =>
            method.Name == "<ByKey_key>k__AggregateEncode");
        Assert.Single(reference.Methods, method =>
            method.Name == "<ByKey_key>k__AggregateDecode");

        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(11, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));
        Assert.Equal(
            1,
            CountCalls(clear.Body.Instructions, "ClearReferenceObjectCollectionScratch"));
    }

    [Fact]
    public void Schema5_reference_collection_views_preserve_detached_behavior_and_graph_rids()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceCollectionManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-collections-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type contractType = runtimeAssembly.GetType(
                ReferenceContractType,
                throwOnError: true)!;
            Type keyType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceMapKey",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;

            Assert.Equal(2, referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.Null(referenceType.GetMethod("ReadLink")!.Invoke(
                root, new object[] { 0 }));
            referenceType.GetMethod("WriteLink")!.Invoke(
                root, new object?[] { 0, child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 0 }));
            referenceType.GetMethod("WriteLinks")!.Invoke(root, new object?[] { null });
            System.Reflection.TargetInvocationException nullLength = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.IsType<NullReferenceException>(nullLength.InnerException);
            System.Reflection.TargetInvocationException nullRead = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 0 }));
            Assert.IsType<NullReferenceException>(nullRead.InnerException);
            System.Reflection.TargetInvocationException nullWrite = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("WriteLink")!.Invoke(
                    root, new object?[] { 0, child }));
            Assert.IsType<NullReferenceException>(nullWrite.InnerException);
            Array links = Array.CreateInstance(contractType, 4);
            links.SetValue(child, 0);
            links.SetValue(child, 1);
            links.SetValue(root, 2);
            links.SetValue(null, 3);
            referenceType.GetMethod("WriteLinks")!.Invoke(root, new object[] { links });
            Assert.Equal(4, referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            Assert.Same(
                root,
                referenceType.GetMethod("ReadLink")!.Invoke(
                    root, new object[] { 2 }));

            Type listType = typeof(List<>).MakeGenericType(contractType);
            object replacement = Activator.CreateInstance(listType)!;
            listType.GetMethod("Add")!.Invoke(replacement, new[] { child });
            referenceType.GetMethod("WriteItems")!.Invoke(root, new[] { replacement });
            Assert.Equal(1, referenceType.GetMethod("ItemCount")!.Invoke(root, null));
            Assert.Same(child, referenceType.GetMethod("ReadItem")!.Invoke(root, new object[] { 0 }));

            Assert.True((bool)referenceType.GetMethod("AddUnique")!.Invoke(
                root, new[] { child })!);
            Assert.True((bool)referenceType.GetMethod("ContainsUnique")!.Invoke(
                root, new[] { child })!);
            referenceType.GetMethod("WriteNamed")!.Invoke(
                root, new object[] { "alpha", child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadNamed")!.Invoke(
                    root, new object[] { "alpha" }));

            object key = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(key, 42);
            referenceType.GetMethod("WriteByKey")!.Invoke(
                root, new[] { key, child });
            Assert.Same(
                child,
                referenceType.GetMethod("ReadByKey")!.Invoke(root, new[] { key }));

            System.Reflection.Assembly engine = typeof(Acacia.Engine.AcaciaScript).Assembly;
            Type graphType = engine.GetType(
                "Acacia.Engine.ScriptReferenceGraphCapture",
                throwOnError: true)!;
            object graph = Activator.CreateInstance(
                graphType,
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic,
                binder: null,
                args: new object[] { 1UL, 0UL },
                culture: null)!;
            object captured = graphType.GetMethod(
                "Capture",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            var dynamicFields = (KeyValuePair<string, byte[]>[])rootNode.GetType()
                .GetProperty("DynamicFields")!.GetValue(rootNode)!;
            Dictionary<string, byte[]> payloads = dynamicFields.ToDictionary(
                pair => pair.Key,
                pair => pair.Value,
                StringComparer.Ordinal);

            Assert.Equal(1, BitConverter.ToInt32(payloads["Items"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Items"], sizeof(int)));
            Assert.Equal(4, BitConverter.ToInt32(payloads["Links"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Links"], sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Links"], 12));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["Links"], 20));
            Assert.Equal(0UL, BitConverter.ToUInt64(payloads["Links"], 28));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Unique"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Unique"], sizeof(int)));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Named"], 0));
            Assert.Equal(5, BitConverter.ToInt32(payloads["Named"], sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Named"], 13));
            Assert.Equal(1, BitConverter.ToInt32(payloads["ByKey"], 0));
            Assert.Equal(4, BitConverter.ToInt32(payloads["ByKey"], sizeof(int)));
            Assert.Equal(42, BitConverter.ToInt32(payloads["ByKey"], 2 * sizeof(int)));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["ByKey"], 3 * sizeof(int)));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            foreach (string memberName in new[] { "Links", "Items", "Unique", "Named", "ByKey" })
            {
                Assert.Null(referenceType.GetField(
                    $"<{memberName}>k__AcaciaReferenceCollectionScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            }
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
            System.Reflection.TargetInvocationException collectedLength = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("LinkCount")!.Invoke(root, null));
            InvalidOperationException collected = Assert.IsType<InvalidOperationException>(
                collectedLength.InnerException);
            Assert.NotEmpty(collected.Message);
            Assert.Equal(
                Acacia.Engine.ReferenceAttachmentState.Collected,
                attached.AcaciaReferenceAttachment.State);
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Schema5_reference_shell_weaves_all_top_level_non_rid_dynamic_roles()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceAllDynamicManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(StatefulReferenceImplementationType);
        PropertyDefinition title = Assert.Single(
            reference.Properties,
            property => property.Name == "Title");
        Assert.Equal(
            1,
            CountCalls(title.GetMethod.Body.Instructions, "ReadReferenceObjectDynamicString"));
        Assert.Equal(
            1,
            CountCalls(title.SetMethod.Body.Instructions, "WriteReferenceObjectDynamicString"));

        Assert.Equal(
            1,
            CountCalls(
                reference.Methods.Single(method =>
                    method.Name == "<Numbers>k__ReferenceArrayGet").Body.Instructions,
                "ReadReferenceObjectArrayElement"));
        Assert.Equal(
            5,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceListView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectListView") == 1));
        Assert.Equal(
            2,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceDictionaryView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectDictionaryView") == 1));
        Assert.Equal(
            2,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceHashSetView", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "CreateReferenceObjectHashSetView") == 1));

        foreach (string codecRole in new[]
                 {
                     "AggregateList_element",
                     "AggregateMap_key",
                     "AggregateMap_value",
                     "AggregateSet_element",
                 })
        {
            Assert.Single(reference.Methods, method =>
                method.Name == $"<{codecRole}>k__AggregateEncode");
            Assert.Single(reference.Methods, method =>
                method.Name == $"<{codecRole}>k__AggregateDecode");
        }

        MethodDefinition capture = reference.Methods.Single(method =>
            method.Name == "CaptureAcaciaReferencePayload");
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicString"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(5, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(2, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.Equal(
            12,
            reference.Methods.Count(method =>
                method.Name.EndsWith("k__ReferenceValueEncode", StringComparison.Ordinal) &&
                CountCalls(method.Body.Instructions, "WriteCollectionValue") == 1));

        MethodDefinition constructor = reference.Methods.Single(method =>
            method.IsConstructor && !method.IsStatic);
        Assert.Equal(
            10,
            constructor.Body.Instructions.Count(instruction =>
                instruction.OpCode == OpCodes.Stfld &&
                instruction.Operand is FieldReference field &&
                field.Name.EndsWith(">k__AcaciaReferenceCollectionScratch", StringComparison.Ordinal)));
        Assert.Contains(constructor.Body.Instructions, instruction =>
            instruction.OpCode == OpCodes.Stfld &&
            (instruction.Operand as FieldReference)?.Name ==
            "<Title>k__AcaciaReferenceScratch");

        MethodDefinition clear = reference.Methods.Single(method =>
            method.Name == "ClearAcaciaReferenceScratch");
        Assert.Equal(22, clear.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Initobj));
        Assert.Equal(
            1,
            CountCalls(clear.Body.Instructions, "ClearReferenceObjectCollectionScratch"));
    }

    [Fact]
    public void Schema5_non_rid_reference_dynamics_preserve_detached_values_and_capture_wire_roles()
    {
        var dll = StageAggregateCompilerFixture(StatefulReferenceAllDynamicManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-non-rid-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly = loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type keyType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceMapKey",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;

            Assert.Equal("seed", referenceType.GetMethod("ReadTitle")!.Invoke(root, null));
            referenceType.GetMethod("WriteTitle")!.Invoke(root, new object?[] { "woven" });
            Assert.Equal("woven", referenceType.GetMethod("ReadTitle")!.Invoke(root, null));
            Assert.Equal(2, referenceType.GetMethod("NumberCount")!.Invoke(root, null));
            referenceType.GetMethod("WriteNumber")!.Invoke(root, new object[] { 1, 6 });
            Assert.Equal(6, referenceType.GetMethod("ReadNumber")!.Invoke(root, new object[] { 1 }));
            referenceType.GetMethod("WriteNumbers")!.Invoke(
                root,
                new object[] { new[] { 9, 10 } });
            referenceType.GetMethod("AddWord")!.Invoke(root, new object[] { "two" });
            Assert.Equal(2, referenceType.GetMethod("WordCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("AssetCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("NodeCount")!.Invoke(root, null));
            Assert.Equal(1, referenceType.GetMethod("ComponentCount")!.Invoke(root, null));

            object aggregateSeven = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateSeven, 7);
            referenceType.GetMethod("AddAggregate")!.Invoke(root, new[] { aggregateSeven });
            object readAggregate = referenceType.GetMethod("ReadAggregate")!.Invoke(
                root,
                new object[] { 1 })!;
            Assert.Equal(7, keyType.GetField("Id")!.GetValue(readAggregate));
            referenceType.GetMethod("WriteScore")!.Invoke(
                root,
                new object[] { "extra", 12 });
            Assert.Equal(
                12,
                referenceType.GetMethod("ReadScore")!.Invoke(
                    root,
                    new object[] { "extra" }));

            object aggregateFour = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateFour, 4);
            object aggregateNine = Activator.CreateInstance(keyType)!;
            keyType.GetField("Id")!.SetValue(aggregateNine, 9);
            referenceType.GetMethod("WriteAggregateMap")!.Invoke(
                root,
                new[] { aggregateSeven, aggregateNine });
            object mapValue = referenceType.GetMethod("ReadAggregateMap")!.Invoke(
                root,
                new[] { aggregateSeven })!;
            Assert.Equal(9, keyType.GetField("Id")!.GetValue(mapValue));
            Assert.False((bool)referenceType.GetMethod("AddWeight")!.Invoke(
                root,
                new object[] { 0.0f })!);
            Assert.True((bool)referenceType.GetMethod("ContainsWeight")!.Invoke(
                root,
                new object[] { -0.0f })!);
            Assert.True((bool)referenceType.GetMethod("AddAggregateSet")!.Invoke(
                root,
                new[] { aggregateSeven })!);
            Assert.False((bool)referenceType.GetMethod("AddAggregateSet")!.Invoke(
                root,
                new[] { aggregateSeven })!);

            System.Reflection.Assembly engine = typeof(Acacia.Engine.AcaciaScript).Assembly;
            Type graphType = engine.GetType(
                "Acacia.Engine.ScriptReferenceGraphCapture",
                throwOnError: true)!;
            object graph = Activator.CreateInstance(
                graphType,
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic,
                binder: null,
                args: new object[] { 1UL, 0UL },
                culture: null)!;
            object captured = graphType.GetMethod(
                "Capture",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Single(nodes.Cast<object>());
            object rootNode = nodes.GetValue(0)!;
            var dynamicFields = (KeyValuePair<string, byte[]>[])rootNode.GetType()
                .GetProperty("DynamicFields")!.GetValue(rootNode)!;
            Dictionary<string, byte[]> payloads = dynamicFields.ToDictionary(
                pair => pair.Key,
                pair => pair.Value,
                StringComparer.Ordinal);
            Assert.Equal(11, payloads.Count);
            Assert.Equal(5, BitConverter.ToInt32(payloads["Title"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Numbers"], 0));
            Assert.Equal(9, BitConverter.ToInt32(payloads["Numbers"], sizeof(int)));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Words"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Assets"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nodes"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Components"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateList"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Scores"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateMap"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Weights"], 0));
            Assert.Equal(2, BitConverter.ToInt32(payloads["AggregateSet"], 0));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            foreach (string memberName in new[]
                     {
                         "Numbers",
                         "Words",
                         "Assets",
                         "Nodes",
                         "Components",
                         "AggregateList",
                         "Scores",
                         "AggregateMap",
                         "Weights",
                         "AggregateSet",
                     })
            {
                Assert.Null(referenceType.GetField(
                    $"<{memberName}>k__AcaciaReferenceCollectionScratch",
                    System.Reflection.BindingFlags.Instance |
                    System.Reflection.BindingFlags.Public |
                    System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
            }
            Assert.Null(referenceType.GetField(
                "<Title>k__AcaciaReferenceScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Schema5_reference_object_nested_aggregate_uses_one_atomic_graph_batch()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulNestedReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition reference = woven.MainModule.GetType(
            StatefulReferenceImplementationType);
        Assert.Contains(
            reference.Fields,
            field => field.Name ==
                "<Nested>k__AcaciaReferenceAggregateScratch");
        MethodDefinition setter = reference.Methods.Single(
            method => method.Name == "set_Nested");
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "BeginReferenceObjectAggregateWrite"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "CommitReferenceObjectAggregateWrite"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageArrayReferenceAggregate"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageListReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "StageDictionaryReferenceAggregate"));
        Assert.Equal(1, CountCalls(setter.Body.Instructions, "StageHashSetReferenceAggregate"));
        MethodDefinition capture = reference.Methods.Single(
            method => method.Name.Contains("CaptureReferenceAggregate", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteFixedReference"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicArray"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicList"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicDictionary"));
        Assert.Equal(1, CountCalls(capture.Body.Instructions, "WriteDynamicSet"));
        Assert.NotNull(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_reference_object_nested_aggregate_preserves_detached_graph_and_clear_guards()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulNestedReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-nested-aggregate-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly =
                loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type aggregateType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceAggregateCollections",
                throwOnError: true)!;
            Type holderType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceHolder",
                throwOnError: true)!;
            Type contractType = runtimeAssembly.GetType(
                ReferenceContractType,
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;
            referenceType.GetMethod("WriteNext")!.Invoke(child, new[] { root });

            object childHolder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(childHolder, child);
            object rootHolder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(rootHolder, root);
            object nested = Activator.CreateInstance(aggregateType)!;
            aggregateType.GetField("Count")!.SetValue(nested, 21);
            aggregateType.GetField("Fixed")!.SetValue(nested, childHolder);
            Array array = Array.CreateInstance(holderType, 2);
            array.SetValue(childHolder, 0);
            array.SetValue(rootHolder, 1);
            aggregateType.GetField("Array")!.SetValue(nested, array);

            Type listType = typeof(List<>).MakeGenericType(holderType);
            object list = Activator.CreateInstance(listType)!;
            listType.GetMethod("Add")!.Invoke(list, new[] { childHolder });
            aggregateType.GetField("List")!.SetValue(nested, list);
            Type dictionaryType = typeof(Dictionary<,>).MakeGenericType(
                typeof(string), holderType);
            object dictionary = Activator.CreateInstance(dictionaryType)!;
            dictionaryType.GetMethod("Add")!.Invoke(
                dictionary,
                new object[] { "child", childHolder });
            aggregateType.GetField("Dictionary")!.SetValue(nested, dictionary);
            Type setType = typeof(HashSet<>).MakeGenericType(holderType);
            object set = Activator.CreateInstance(setType)!;
            Assert.True((bool)setType.GetMethod("Add")!.Invoke(set, new[] { childHolder })!);
            aggregateType.GetField("Set")!.SetValue(nested, set);

            referenceType.GetMethod("WriteNestedWhole")!.Invoke(root, new[] { nested });
            Assert.Equal(21, referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            Assert.Same(child, referenceType.GetMethod("ReadNestedFixed")!.Invoke(root, null));
            referenceType.GetMethod("WriteNestedCount")!.Invoke(root, new object[] { 22 });
            Assert.Equal(22, referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            referenceType.GetMethod("AddNestedList")!.Invoke(root, new[] { childHolder });
            Assert.False((bool)referenceType.GetMethod("AddNestedSet")!.Invoke(
                root,
                new[] { childHolder })!);

            System.Reflection.Assembly engine = typeof(Acacia.Engine.AcaciaScript).Assembly;
            Type graphType = engine.GetType(
                "Acacia.Engine.ScriptReferenceGraphCapture",
                throwOnError: true)!;
            object graph = Activator.CreateInstance(
                graphType,
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic,
                binder: null,
                args: new object[] { 1UL, 0UL },
                culture: null)!;
            object captured = graphType.GetMethod(
                "Capture",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            byte[] fixedBlob = (byte[])rootNode.GetType()
                .GetProperty("FixedBlob")!.GetValue(rootNode)!;
            Assert.Equal(2UL, BitConverter.ToUInt64(fixedBlob, 24));
            var dynamicFields = (KeyValuePair<string, byte[]>[])rootNode.GetType()
                .GetProperty("DynamicFields")!.GetValue(rootNode)!;
            Dictionary<string, byte[]> payloads = dynamicFields.ToDictionary(
                pair => pair.Key,
                pair => pair.Value,
                StringComparer.Ordinal);
            Assert.Equal(2, BitConverter.ToInt32(payloads["Nested.Array"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["Nested.Array"], 8));
            Assert.Equal(1UL, BitConverter.ToUInt64(payloads["Nested.Array"], 20));
            Assert.Equal(2, BitConverter.ToInt32(payloads["Nested.List"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nested.Dictionary"], 0));
            Assert.Equal(1, BitConverter.ToInt32(payloads["Nested.Set"], 0));

            Acacia.Engine.IAcaciaReferenceObject attached =
                (Acacia.Engine.IAcaciaReferenceObject)root;
            attached.BindAcaciaReference(1, 2, 3, 4, 5);
            attached.ClearAcaciaReferenceScratch();
            object cleared = referenceType.GetField(
                "<Nested>k__AcaciaReferenceAggregateScratch",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.Public |
                System.Reflection.BindingFlags.NonPublic)!.GetValue(root)!;
            Assert.Equal(0, aggregateType.GetField("Count")!.GetValue(cleared));
            Assert.Null(aggregateType.GetField("List")!.GetValue(cleared));
            attached.InvalidateAcaciaReference(1, 2, 3, 4, 5);
            System.Reflection.TargetInvocationException collectedRead = Assert.Throws<
                System.Reflection.TargetInvocationException>(() =>
                referenceType.GetMethod("ReadNestedCount")!.Invoke(root, null));
            Assert.IsType<InvalidOperationException>(collectedRead.InnerException);
            Assert.Equal(
                Acacia.Engine.ReferenceAttachmentState.Collected,
                attached.AcaciaReferenceAttachment.State);
            Assert.True(contractType.IsAssignableFrom(referenceType));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Fact]
    public void Schema5_reference_array_rejects_managed_element_addresses_before_weaving()
    {
        var dll = StageAggregateCompilerFixture(AddressReferenceArrayManifest());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(
            "managed references to reference-type array elements are not ECS-stable",
            error.Message,
            StringComparison.Ordinal);
        Assert.Contains("ElementReference", error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_reference_contract_rejects_unassignable_shipped_implementation()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root, UnrelatedReferenceImplementationType);
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;
        field["defaultValue"] = null;
        field["referenceContract"] = ReferenceContractJson(UnrelatedReferenceImplementationType);

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(UnrelatedReferenceImplementationType, error.Message);
        Assert.Contains("not assignable", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_reference_contract_rejects_user_authored_attachment_interface()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root, ForgedReferenceImplementationType);
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;
        field["defaultValue"] = null;
        field["referenceContract"] = ReferenceContractJson(ForgedReferenceImplementationType);

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(ForgedReferenceImplementationType, error.Message);
        Assert.Contains("Weaver-owned", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_direct_reference_array_uses_atomic_reference_backend()
    {
        var dll = StageAggregateCompilerFixture(
            DynamicReferenceManifest(false, "Payloads", 1));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == "Payloads");
        MethodDefinition getter = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArrayGet");
        MethodDefinition setter = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArraySet");
        MethodDefinition length = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArrayLen");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<Payloads>k__ArraySetAll");
        Assert.Equal(
            1,
            CountCalls(getter.Body.Instructions, "ReadSerializedReferenceArrayElement"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "WriteSerializedReferenceArrayElement"));
        Assert.Equal(1, CountCalls(length.Body.Instructions, "ReadArrayLength"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeSerializedReferenceArray"));
    }

    [Theory]
    [InlineData(
        "PayloadList",
        2,
        "<PayloadList>k__ListShim",
        "CreateSerializedReferenceListShim",
        "<PayloadList>k__ListSetAll",
        "WriteWholeSerializedReferenceList")]
    [InlineData(
        "PayloadMap",
        3,
        "<PayloadMap>k__DictionaryShim",
        "CreateSerializedReferenceDictionaryValueShim",
        "<PayloadMap>k__DictionarySetAll",
        "WriteWholeSerializedReferenceDictionary")]
    [InlineData(
        "PayloadSet",
        4,
        "<PayloadSet>k__HashSetShim",
        "CreateSerializedReferenceHashSetShim",
        "<PayloadSet>k__HashSetSetAll",
        "WriteWholeSerializedReferenceHashSet")]
    public void Schema5_direct_reference_collection_uses_atomic_reference_backend(
        string fieldName,
        int kind,
        string shimMethodName,
        string shimFactoryName,
        string setAllMethodName,
        string setAllHelperName)
    {
        var dll = StageAggregateCompilerFixture(
            DynamicReferenceManifest(false, fieldName, kind));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(script.Fields, field => field.Name == fieldName);
        MethodDefinition shim = script.Methods.Single(method => method.Name == shimMethodName);
        MethodDefinition setAll = script.Methods.Single(method => method.Name == setAllMethodName);
        Assert.Equal(1, CountCalls(shim.Body.Instructions, shimFactoryName));
        Assert.Equal(1, CountCalls(setAll.Body.Instructions, setAllHelperName));
    }

    [Fact]
    public void Schema5_reference_dictionary_supports_aggregate_keys_without_rid_leaves()
    {
        var dll = StageAggregateCompilerFixture(
            AggregateKeyReferenceDictionaryManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "AggregateKeyPayloadMap");
        MethodDefinition shim = script.Methods.Single(
            method => method.Name == "<AggregateKeyPayloadMap>k__DictionaryShim");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<AggregateKeyPayloadMap>k__DictionarySetAll");
        Assert.Equal(
            1,
            CountCalls(shim.Body.Instructions, "CreateSerializedReferenceDictionaryValueShim"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeSerializedReferenceDictionary"));
        Assert.Equal(2, shim.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Ldftn));
        Assert.Equal(2, setAll.Body.Instructions.Count(instruction =>
            instruction.OpCode == OpCodes.Ldftn));
    }

    [Theory]
    [InlineData(false, "cannot use direct reference dictionary key tag 20")]
    [InlineData(true, "cannot contain reference RID leaves in a dictionary key layout")]
    public void Schema5_rid_dictionary_keys_remain_schema_rejections(
        bool nested,
        string expected)
    {
        JsonObject root = JsonNode.Parse(AggregateKeyReferenceDictionaryManifest())!
            .AsObject();
        JsonObject field = root["types"]![0]!["dynamicFields"]![0]!.AsObject();
        if (nested)
        {
            JsonObject leaf = field["keyLayout"]![0]!.AsObject();
            leaf["tag"] = 20;
            leaf["referenceContract"] = ReferenceContractJson();
        }
        else
        {
            field["keyTag"] = 20;
            field["keyLayout"] = new JsonArray();
        }

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_valid_aggregate_leaf_rid_contract_emits_graph_aware_array_accessors()
    {
        var dll = StageAggregateCompilerFixture(DynamicReferenceManifest(aggregateElement: true));
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        MethodDefinition getter = script.Methods.Single(
            method => method.Name == "<Holders>k__ArrayGet");
        MethodDefinition setter = script.Methods.Single(
            method => method.Name == "<Holders>k__ArraySet");
        MethodDefinition length = script.Methods.Single(
            method => method.Name == "<Holders>k__ArrayLen");
        MethodDefinition setAll = script.Methods.Single(
            method => method.Name == "<Holders>k__ArraySetAll");
        Assert.Equal(
            1,
            CountCalls(getter.Body.Instructions, "ReadReferenceAggregateArrayElement"));
        Assert.Equal(
            1,
            CountCalls(setter.Body.Instructions, "WriteReferenceAggregateArrayElement"));
        Assert.Equal(
            1,
            CountCalls(length.Body.Instructions, "ReadReferenceAggregateArrayLength"));
        Assert.Equal(
            1,
            CountCalls(setAll.Body.Instructions, "WriteWholeReferenceAggregateArray"));
        MethodDefinition encode = script.Methods.Single(method =>
            method.Name.Contains("AggregateReferenceEncode", StringComparison.Ordinal));
        MethodDefinition decode = script.Methods.Single(method =>
            method.Name.Contains("AggregateReferenceDecode", StringComparison.Ordinal));
        Assert.Equal(1, CountCalls(encode.Body.Instructions, "WriteSerializedReference"));
        Assert.Equal(1, CountCalls(decode.Body.Instructions, "ReadSerializedReference"));
        Assert.NotNull(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData(
        "HolderList",
        2,
        "<HolderList>k__ListShim",
        "CreateReferenceAggregateListShim",
        "<HolderList>k__ListSetAll",
        "WriteWholeReferenceAggregateList")]
    [InlineData(
        "HolderMap",
        3,
        "<HolderMap>k__DictionaryShim",
        "CreateReferenceAggregateDictionaryValueShim",
        "<HolderMap>k__DictionarySetAll",
        "WriteWholeReferenceAggregateDictionary")]
    [InlineData(
        "HolderSet",
        4,
        "<HolderSet>k__HashSetShim",
        "CreateReferenceAggregateHashSetShim",
        "<HolderSet>k__HashSetSetAll",
        "WriteWholeReferenceAggregateHashSet")]
    public void Schema5_script_rid_aggregate_collection_roles_use_graph_backend(
        string fieldName,
        int kind,
        string getterName,
        string createName,
        string setterName,
        string writeName)
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement: true))!
            .AsObject();
        JsonObject field = root["types"]![0]!["dynamicFields"]![0]!.AsObject();
        JsonArray layout = field["elementLayout"]!.AsArray();
        field["name"] = fieldName;
        field["memberPath"] = new JsonArray(fieldName);
        field["kind"] = kind;
        if (kind == 3)
        {
            field["elementTag"] = 0;
            field["keyTag"] = 13;
            field["valueTag"] = 19;
            field["elementLayout"] = new JsonArray();
            field["valueLayout"] = layout.DeepClone();
        }

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == getterName).Body.Instructions,
                createName));
        Assert.Equal(
            1,
            CountCalls(
                script.Methods.Single(method => method.Name == setterName).Body.Instructions,
                writeName));
    }

    [Fact]
    public void Schema5_script_nested_rid_aggregate_collections_share_one_root_batch()
    {
        var dll = StageAggregateCompilerFixture(
            NestedScriptReferenceAggregateManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(ReferenceScriptType);
        Assert.DoesNotContain(
            script.Fields,
            field => field.Name == "AggregateCollections");
        PropertyDefinition aggregate = script.Properties.Single(
            property => property.Name == "AggregateCollections");
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "BeginAggregateRootWrite"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageSerializedReference"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageArrayReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageListReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(
                aggregate.SetMethod.Body.Instructions,
                "StageDictionaryReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "StageHashSetReferenceAggregate"));
        Assert.Equal(
            1,
            CountCalls(aggregate.SetMethod.Body.Instructions, "CommitAggregateRootWrite"));
    }

    [Fact]
    public void Schema5_reference_object_rid_aggregate_roles_emit_graph_aware_views_and_capture()
    {
        var dll = StageAggregateCompilerFixture(
            StatefulReferenceAggregateRoleManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using (var woven = AssemblyDefinition.ReadAssembly(dll))
        {
            TypeDefinition reference = woven.MainModule.GetType(
                StatefulReferenceImplementationType);
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceArray>k__ReferenceArrayGet").Body.Instructions,
                    "ReadReferenceObjectReferenceAggregateArrayElement"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceList>k__ReferenceListView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateListView"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceMap>k__ReferenceDictionaryView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateDictionaryValueView"));
            Assert.Equal(
                1,
                CountCalls(
                    reference.Methods.Single(method =>
                        method.Name ==
                        "<AggregateReferenceSet>k__ReferenceHashSetView").Body.Instructions,
                    "CreateReferenceObjectReferenceAggregateHashSetView"));
            Assert.Equal(
                4,
                reference.Methods.Count(method =>
                    method.Name.EndsWith("k__ReferenceValueEncode", StringComparison.Ordinal) &&
                    CountCalls(
                        method.Body.Instructions,
                        "WriteReferenceAggregateCollectionValue") == 1));
        }

        var loadContext = new AssemblyLoadContext(
            "acacia-reference-aggregate-roles-" + Guid.NewGuid().ToString("N"),
            isCollectible: true);
        loadContext.Resolving += (_, name) =>
            name.Name == "Acacia.Engine" ? typeof(Acacia.Engine.AcaciaScript).Assembly : null;
        try
        {
            System.Reflection.Assembly runtimeAssembly =
                loadContext.LoadFromAssemblyPath(dll);
            Type referenceType = runtimeAssembly.GetType(
                StatefulReferenceImplementationType,
                throwOnError: true)!;
            Type holderType = runtimeAssembly.GetType(
                "Acacia.Weaver.TestFixtures.ReferenceHolder",
                throwOnError: true)!;
            object root = Activator.CreateInstance(referenceType)!;
            object child = Activator.CreateInstance(referenceType)!;
            referenceType.GetMethod("WriteNext")!.Invoke(child, new[] { root });
            object holder = Activator.CreateInstance(holderType)!;
            holderType.GetField("Nested")!.SetValue(holder, child);

            referenceType.GetMethod("WriteAggregateReferenceArray")!.Invoke(
                root,
                new object[] { 0, holder });
            referenceType.GetMethod("AddAggregateReferenceList")!.Invoke(
                root,
                new[] { holder });
            referenceType.GetMethod("WriteAggregateReferenceMap")!.Invoke(
                root,
                new object[] { "x", holder });
            Assert.True((bool)referenceType.GetMethod("AddAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);
            Assert.False((bool)referenceType.GetMethod("AddAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);
            Assert.True((bool)referenceType.GetMethod("ContainsAggregateReferenceSet")!.Invoke(
                root,
                new[] { holder })!);

            System.Reflection.Assembly engine = typeof(Acacia.Engine.AcaciaScript).Assembly;
            Type graphType = engine.GetType(
                "Acacia.Engine.ScriptReferenceGraphCapture",
                throwOnError: true)!;
            object graph = Activator.CreateInstance(
                graphType,
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic,
                binder: null,
                args: new object[] { 1UL, 0UL },
                culture: null)!;
            object captured = graphType.GetMethod(
                "Capture",
                System.Reflection.BindingFlags.Instance |
                System.Reflection.BindingFlags.NonPublic)!.Invoke(graph, new[] { root })!;
            Array nodes = (Array)captured.GetType().GetProperty("Nodes")!.GetValue(captured)!;
            Assert.Equal(2, nodes.Length);
            object rootNode = nodes.GetValue(0)!;
            var dynamicFields = (KeyValuePair<string, byte[]>[])rootNode.GetType()
                .GetProperty("DynamicFields")!.GetValue(rootNode)!;
            Dictionary<string, byte[]> payloads = dynamicFields.ToDictionary(
                pair => pair.Key,
                pair => pair.Value,
                StringComparer.Ordinal);
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceArray"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceArray"], 8));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceList"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceList"], 8));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceMap"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceMap"], 13));
            Assert.Equal(1, BitConverter.ToInt32(payloads["AggregateReferenceSet"], 0));
            Assert.Equal(2UL, BitConverter.ToUInt64(payloads["AggregateReferenceSet"], 8));
        }
        finally
        {
            loadContext.Unload();
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Schema5_dynamic_rid_contract_must_match_compiled_role_type(bool aggregateElement)
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement))!.AsObject();
        JsonObject contract = aggregateElement
            ? root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!["referenceContract"]!
                .AsObject()
            : root["types"]![0]!["dynamicFields"]![0]!["referenceContract"]!.AsObject();
        const string alternateContract =
            "Acacia.Weaver.TestFixtures.IAlternateReferencePayload";
        contract["declaredType"] = alternateContract;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains(
            $"does not exactly match manifest contract '{alternateContract}'",
            error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Fact]
    public void Schema5_aggregate_rid_layout_path_must_resolve_before_runtime_gate()
    {
        JsonObject root = JsonNode.Parse(DynamicReferenceManifest(aggregateElement: true))!
            .AsObject();
        root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!["path"] =
            "Missing";

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        WeaverException error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("RID layout path 'Missing' names missing serialized field", error.Message);
        Assert.Null(Weaver.Inspect(dll));
    }

    [Theory]
    [InlineData("fixed")]
    [InlineData("dynamic")]
    [InlineData("layout")]
    public void Schema5_non_rid_roles_require_null_reference_contract(string role)
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(
            role == "layout" ? AggregateCollectionManifest() : AggregateRootManifest()))!
            .AsObject();
        JsonObject entry = role switch
        {
            "fixed" => root["types"]![0]!["fixedFields"]![0]!.AsObject(),
            "dynamic" => root["types"]![0]!["dynamicFields"]![0]!.AsObject(),
            "layout" => root["types"]![0]!["dynamicFields"]![0]!["elementLayout"]![0]!
                .AsObject(),
            _ => throw new InvalidOperationException(role),
        };
        entry["referenceContract"] = ReferenceContractJson();

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("non-RID role requires a null referenceContract", error.Message);
    }

    [Fact]
    public void Schema5_rid_role_requires_reference_contract_object()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["rustType"] = "u64";
        field["size"] = 8;
        field["align"] = 8;
        field["typeTag"] = 20;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("RID role requires a referenceContract object", error.Message);
    }

    [Fact]
    public void Schema5_reference_type_must_be_factory_eligible()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        AddReferenceImplementationType(root);
        root["referenceTypes"]![0]!["factoryEligible"] = false;

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));

        Assert.Contains("'factoryEligible' must be true", error.Message);
    }

    [Theory]
    [InlineData("root_extra", "unexpected property 'extra'")]
    [InlineData("byte_overflow", "integer from 0 through 255")]
    [InlineData("dot_member", "dot-qualified memberPath segment")]
    [InlineData("duplicate_layout", "duplicate or prefix-conflicting")]
    [InlineData("prefix_layout", "duplicate or prefix-conflicting")]
    [InlineData("nonaggregate_layout", "non-empty elementLayout")]
    [InlineData("aggregate_empty", "elementLayout is empty")]
    [InlineData("reference_key", "direct reference dictionary key tag 17")]
    [InlineData("aggregate_scalar", "scalar kind cannot use aggregate value tag 19")]
    public void Schema4_parser_rejects_malformed_role_and_path_metadata(
        string flaw,
        string expected)
    {
        string manifest = MalformedSchema4Manifest(flaw);
        var dll = StageAggregateCompilerFixture(manifest);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
    }

    [Fact]
    public void Schema4_alias_metadata_is_input_only_and_keeps_canonical_member_resolution()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        JsonObject type = root["types"]![0]!.AsObject();
        type["typeAliases"] = new JsonArray("Acacia.Weaver.TestFixtures.LegacyAggregateRootScript");
        type["fixedFields"]![0]!.AsObject()["aliases"] =
            new JsonArray("LegacySettings._secret");
        type["dynamicFields"]![0]!.AsObject()["aliases"] =
            new JsonArray("LegacySettings.Samples");
        type["aggregateFields"]![0]!.AsObject()["aliases"] =
            new JsonArray("LegacySettings");

        var dll = StageAggregateCompilerFixture(root.ToJsonString());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        Assert.Contains(script.Properties, property => property.Name == "Settings");
        Assert.DoesNotContain(script.Properties, property => property.Name == "LegacySettings");
        Assert.DoesNotContain(script.Fields, field => field.Name.Contains("LegacySettings", StringComparison.Ordinal));
    }

    [Fact]
    public void Schema4_parser_rejects_missing_alias_metadata()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        root["types"]![0]!["fixedFields"]![0]!.AsObject().Remove("aliases");
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        ReplaceManifestJsonRaw(dll, root.ToJsonString());

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("missing required property 'aliases'", error.Message);
    }

    [Fact]
    public void Schema4_parser_rejects_alias_collision_with_a_sibling_canonical_path()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        JsonArray fixedFields = root["types"]![0]!["fixedFields"]!.AsArray();
        fixedFields[1]!.AsObject()["aliases"] = new JsonArray("Settings._secret");
        var dll = StageAggregateCompilerFixture(root.ToJsonString());

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("duplicate or prefix-conflicting accepted paths", error.Message);
    }

    [Theory]
    [InlineData("__acacia")]
    [InlineData("__acacia.enabled")]
    public void Schema4_parser_rejects_reserved_script_metadata_alias_paths(string alias)
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        root["types"]![0]!["fixedFields"]![0]!.AsObject()["aliases"] =
            new JsonArray(alias);
        var dll = StageAggregateCompilerFixture(root.ToJsonString());

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("reserved script metadata namespace", error.Message);
        Assert.Contains(alias, error.Message);
    }

    [Fact]
    public void Schema4_parser_rejects_reserved_canonical_script_field_path()
    {
        JsonObject root = JsonNode.Parse(WithSchema4Aliases(AggregateRootManifest()))!.AsObject();
        JsonObject field = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        field["name"] = "__acacia";
        field["memberPath"] = new JsonArray("__acacia");
        var dll = StageAggregateCompilerFixture(root.ToJsonString());

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("reserved script metadata namespace", error.Message);
        Assert.Contains("__acacia", error.Message);
    }

    [Fact]
    public void Schema4_rewritten_control_flow_has_only_valid_long_targets()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));

        using var woven = AssemblyDefinition.ReadAssembly(dll);
        TypeDefinition script = woven.MainModule.GetType(AggregateRootScriptFqn);
        foreach (MethodDefinition method in script.Methods.Where(method => method.HasBody))
        {
            var instructions = new HashSet<Instruction>(method.Body.Instructions);
            Assert.DoesNotContain(method.Body.Instructions, instruction =>
                instruction.OpCode.OperandType == OperandType.ShortInlineBrTarget);
            Assert.All(method.Body.Instructions.Where(instruction =>
                instruction.Operand is Instruction), instruction =>
                Assert.Contains((Instruction)instruction.Operand, instructions));
            Assert.All(method.Body.Instructions.Where(instruction =>
                instruction.Operand is Instruction[]), instruction =>
                Assert.All((Instruction[])instruction.Operand, target =>
                    Assert.Contains(target, instructions)));
        }
    }

    [Fact]
    public void Weaver_rejects_schema4_manifest_without_compatibility()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        ReplaceManifestJsonRaw(
            dll,
            "{\"schemaVersion\":4,\"referenceTypes\":[],\"types\":[]}");
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("targets schema version 5", error.Message);
    }

    [Fact]
    public void Schema5_v8_marked_aggregate_assembly_requires_a_clean_rebuild()
    {
        var dll = StageAggregateCompilerFixture(AggregateRootManifest());
        Weaver.Run(new WeaveOptions(dll, ReferencePaths));
        using (var assembly = AssemblyDefinition.ReadAssembly(
                   dll,
                   new ReaderParameters { InMemory = true }))
        {
            CustomAttribute marker = assembly.CustomAttributes.Single(attribute =>
                attribute.AttributeType.FullName == MarkerPass.MarkerFullName);
            marker.ConstructorArguments[0] = new CustomAttributeArgument(
                marker.ConstructorArguments[0].Type,
                8);
            WriteSchema4FixtureAssembly(assembly, dll);
        }

        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains("version 8", error.Message);
        Assert.Contains($"version {Weaver.Version}", error.Message);
        Assert.Contains("Rebuild from an unweaved original", error.Message);
    }

    [Theory]
    [InlineData(CollectionFixtureFlaw.DictionaryLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.SetLdflda, "managed address")]
    [InlineData(CollectionFixtureFlaw.ConcreteDictionarySink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ConcreteProjectionSink, "Keys")]
    [InlineData(CollectionFixtureFlaw.CollectionsMarshal, "CollectionsMarshal")]
    [InlineData(CollectionFixtureFlaw.CustomComparer, "custom comparer")]
    [InlineData(CollectionFixtureFlaw.UnsupportedMember, "no live-view equivalent")]
    [InlineData(CollectionFixtureFlaw.ObjectSink, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.ReferenceEqualsNull, "System.Object::ReferenceEquals")]
    [InlineData(CollectionFixtureFlaw.GetType, "System.Object::GetType")]
    [InlineData(CollectionFixtureFlaw.SetObjectSink, "concrete HashSet")]
    [InlineData(CollectionFixtureFlaw.MixedProjectionProducer, "mixed or non-woven projection producers")]
    [InlineData(CollectionFixtureFlaw.MixedDictionaryEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedSetEnumeratorProducer, "mixed or non-woven collection producers")]
    [InlineData(CollectionFixtureFlaw.MixedCompoundDictionaryLocal, "concrete Dictionary")]
    [InlineData(CollectionFixtureFlaw.CompoundDictionaryLocalAddress, "concrete Dictionary")]
    public void Tier45_collection_misuse_is_rejected_loudly(
        CollectionFixtureFlaw flaw, string expected)
    {
        var dll = BuildTier45CollectionFixtureAssembly(flaw: flaw);
        var error = Assert.Throws<WeaverException>(
            () => Weaver.Run(new WeaveOptions(dll, ReferencePaths)));
        Assert.Contains(expected, error.Message);
        Assert.Contains(CollectionScriptFqn, error.Message);
    }

    private static string BuildTier45CollectionFixtureAssembly(
        byte dictionaryKeyTag = 1,
        bool omitDictionaryKeyTag = false,
        bool omitSetElementTag = false,
        byte dictionaryValueTag = 13,
        byte setElementTag = 1,
        CollectionFixtureFlaw flaw = CollectionFixtureFlaw.None,
        bool withCompoundIndexers = false)
    {
        var dir = Path.Combine(
            Path.GetTempPath(), "acacia-weaver-tier45-collections-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);
        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBaseCtor = module.ImportReference(scriptBaseDefinition.Methods.Single(
            m => m.IsConstructor && !m.IsStatic && m.Parameters.Count == 0));
        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedCollectionScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            module.ImportReference(scriptBaseDefinition));
        module.Types.Add(script);

        Type dictClr = typeof(Dictionary<int, string>);
        Type dictEnumClr = typeof(Dictionary<int, string>.Enumerator);
        Type keysClr = typeof(Dictionary<int, string>.KeyCollection);
        Type keyEnumClr = typeof(Dictionary<int, string>.KeyCollection.Enumerator);
        Type valuesClr = typeof(Dictionary<int, string>.ValueCollection);
        Type valueEnumClr = typeof(Dictionary<int, string>.ValueCollection.Enumerator);
        Type setClr = typeof(HashSet<int>);
        Type setEnumClr = typeof(HashSet<int>.Enumerator);
        Type namesClr = typeof(Dictionary<string, int>);
        var dictDefaultCtor = module.ImportReference(dictClr.GetConstructor(Type.EmptyTypes)!);
        var setDefaultCtor = module.ImportReference(setClr.GetConstructor(Type.EmptyTypes)!);
        var dictComparerCtor = module.ImportReference(dictClr.GetConstructor(
            new[] { typeof(IEqualityComparer<int>) })!);
        var namesComparerCtor = module.ImportReference(namesClr.GetConstructor(
            new[] { typeof(IEqualityComparer<string>) })!);

        GenericInstanceType Close(TypeReference open, params TypeReference[] arguments)
        {
            var closed = new GenericInstanceType(module.ImportReference(open));
            foreach (TypeReference argument in arguments)
            {
                closed.GenericArguments.Add(module.ImportReference(argument));
            }
            return closed;
        }

        var dictionaryOpen = module.ImportReference(typeof(Dictionary<,>));
        var hashSetOpen = module.ImportReference(typeof(HashSet<>));
        var dictionaryOpenDefinition = dictionaryOpen.Resolve();
        var hashSetOpenDefinition = hashSetOpen.Resolve();
        var dictionaryOpenCtor = module.ImportReference(dictionaryOpenDefinition.Methods.Single(
            method => method.IsConstructor && method.Parameters.Count == 0));
        var hashSetOpenCtor = module.ImportReference(hashSetOpenDefinition.Methods.Single(
            method => method.IsConstructor && method.Parameters.Count == 0));
        TypeReference intType = module.TypeSystem.Int32;
        TypeReference nodeType = module.ImportReference(engine.MainModule.GetType("Acacia.Engine.Node"));
        TypeReference cameraType = module.ImportReference(engine.MainModule.GetType("Acacia.Engine.Camera3D"));
        TypeReference nodeAssetType = module.ImportReference(engine.MainModule.GetType("Acacia.Engine.NodeAsset"));
        TypeReference assetRefType = Close(
            engine.MainModule.GetType("Acacia.Engine.AssetRef`1"), nodeAssetType);

        GenericInstanceType assetDictionaryType = Close(dictionaryOpen, intType, assetRefType);
        GenericInstanceType nodeDictionaryType = Close(dictionaryOpen, intType, nodeType);
        GenericInstanceType cameraDictionaryType = Close(dictionaryOpen, intType, cameraType);
        GenericInstanceType assetSetType = Close(hashSetOpen, assetRefType);
        GenericInstanceType nodeSetType = Close(hashSetOpen, nodeType);
        GenericInstanceType cameraSetType = Close(hashSetOpen, cameraType);

        TypeReference dictType = module.ImportReference(dictClr);
        TypeReference setType = module.ImportReference(setClr);
        TypeReference namesType = module.ImportReference(namesClr);
        var lookup = new FieldDefinition("Lookup", FieldAttributes.Public, dictType);
        var names = new FieldDefinition("Names", FieldAttributes.Public, namesType);
        var seen = new FieldDefinition("Seen", FieldAttributes.Public, setType);
        var assetLookup = new FieldDefinition("AssetLookup", FieldAttributes.Public, assetDictionaryType);
        var nodeLookup = new FieldDefinition("NodeLookup", FieldAttributes.Public, nodeDictionaryType);
        var cameraLookup = new FieldDefinition("CameraLookup", FieldAttributes.Public, cameraDictionaryType);
        var assetSet = new FieldDefinition("AssetSet", FieldAttributes.Public, assetSetType);
        var nodeSet = new FieldDefinition("NodeSet", FieldAttributes.Public, nodeSetType);
        var cameraSet = new FieldDefinition("CameraSet", FieldAttributes.Public, cameraSetType);
        script.Fields.Add(lookup);
        script.Fields.Add(names);
        script.Fields.Add(seen);
        script.Fields.Add(assetLookup);
        script.Fields.Add(nodeLookup);
        script.Fields.Add(cameraLookup);
        script.Fields.Add(assetSet);
        script.Fields.Add(nodeSet);
        script.Fields.Add(cameraSet);

        MethodReference Method(Type owner, string methodName, params Type[] parameters)
            => module.ImportReference(owner.GetMethod(methodName, parameters)!);

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ci = ctor.Body.GetILProcessor();
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, module.ImportReference(
            typeof(EqualityComparer<int>).GetProperty("Default")!.GetMethod!));
        ci.Emit(OpCodes.Newobj, dictComparerCtor);
        ci.Emit(OpCodes.Stfld, lookup);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, module.ImportReference(
            typeof(StringComparer).GetProperty("Ordinal")!.GetMethod!));
        ci.Emit(OpCodes.Newobj, namesComparerCtor);
        ci.Emit(OpCodes.Stfld, names);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, setDefaultCtor);
        ci.Emit(OpCodes.Stfld, seen);
        foreach ((FieldDefinition field, GenericInstanceType fieldType, MethodReference openCtor) in new[]
        {
            (assetLookup, assetDictionaryType, dictionaryOpenCtor),
            (nodeLookup, nodeDictionaryType, dictionaryOpenCtor),
            (cameraLookup, cameraDictionaryType, dictionaryOpenCtor),
            (assetSet, assetSetType, hashSetOpenCtor),
            (nodeSet, nodeSetType, hashSetOpenCtor),
            (cameraSet, cameraSetType, hashSetOpenCtor),
        })
        {
            ci.Emit(OpCodes.Ldarg_0);
            ci.Emit(OpCodes.Newobj, MakeHostInstanceGeneric(openCtor, fieldType));
            ci.Emit(OpCodes.Stfld, field);
        }
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, scriptBaseCtor);
        ci.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var exercise = new MethodDefinition("Exercise", MethodAttributes.Public, module.TypeSystem.Void);
        exercise.Body.InitLocals = true;
        var dictEnumerator = new VariableDefinition(module.ImportReference(dictEnumClr));
        var keyEnumerator = new VariableDefinition(module.ImportReference(keyEnumClr));
        var valueEnumerator = new VariableDefinition(module.ImportReference(valueEnumClr));
        var setEnumerator = new VariableDefinition(module.ImportReference(setEnumClr));
        var removed = new VariableDefinition(module.TypeSystem.String);
        var keyCollection = new VariableDefinition(module.ImportReference(keysClr));
        exercise.Body.Variables.Add(dictEnumerator);
        exercise.Body.Variables.Add(keyEnumerator);
        exercise.Body.Variables.Add(valueEnumerator);
        exercise.Body.Variables.Add(setEnumerator);
        exercise.Body.Variables.Add(removed);
        exercise.Body.Variables.Add(keyCollection);
        ILProcessor il = exercise.Body.GetILProcessor();

        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup); il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Ldstr, "one"); il.Emit(OpCodes.Callvirt, Method(dictClr, "set_Item", typeof(int), typeof(string)));
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup); il.Emit(OpCodes.Ldc_I4_2);
        il.Emit(OpCodes.Ldstr, "two"); il.Emit(OpCodes.Callvirt, Method(dictClr, "TryAdd", typeof(int), typeof(string)));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup); il.Emit(OpCodes.Ldc_I4_3);
        il.Emit(OpCodes.Ldloca, removed);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "Remove", typeof(int), typeof(string).MakeByRefType()));
        il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Count")); il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Comparer")); il.Emit(OpCodes.Pop);

        void EmitEnumeratorProbe(
            FieldDefinition field,
            MethodReference? projection,
            Type collectionType,
            Type enumType,
            VariableDefinition local)
        {
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Ldfld, field);
            if (projection is not null)
            {
                il.Emit(OpCodes.Callvirt, projection);
            }
            il.Emit(OpCodes.Callvirt, Method(collectionType, "GetEnumerator"));
            il.Emit(OpCodes.Stloc, local);
            il.Emit(OpCodes.Ldloca, local);
            il.Emit(OpCodes.Call, Method(enumType, "get_Current"));
            il.Emit(OpCodes.Pop);
            il.Emit(OpCodes.Ldloca, local);
            il.Emit(OpCodes.Call, Method(enumType, "MoveNext"));
            il.Emit(OpCodes.Pop);
        }

        EmitEnumeratorProbe(lookup, null, dictClr, dictEnumClr, dictEnumerator);
        EmitEnumeratorProbe(
            lookup, Method(dictClr, "get_Keys"), keysClr, keyEnumClr, keyEnumerator);
        EmitEnumeratorProbe(
            lookup, Method(dictClr, "get_Values"), valuesClr, valueEnumClr, valueEnumerator);

        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
        il.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count")); il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Values"));
        il.Emit(OpCodes.Callvirt, Method(valuesClr, "get_Count")); il.Emit(OpCodes.Pop);

        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, lookup);
        il.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys")); il.Emit(OpCodes.Stloc, keyCollection);
        il.Emit(OpCodes.Ldloc, keyCollection);
        il.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count")); il.Emit(OpCodes.Pop);

        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, seen); il.Emit(OpCodes.Ldc_I4_1);
        il.Emit(OpCodes.Callvirt, Method(setClr, "Add", typeof(int))); il.Emit(OpCodes.Pop);
        il.Emit(OpCodes.Ldarg_0); il.Emit(OpCodes.Ldfld, seen);
        il.Emit(OpCodes.Callvirt, Method(setClr, "get_Comparer")); il.Emit(OpCodes.Pop);
        EmitEnumeratorProbe(seen, null, setClr, setEnumClr, setEnumerator);
        il.Emit(OpCodes.Ret);
        script.Methods.Add(exercise);

        if (withCompoundIndexers)
        {
            var getCompoundKey = new MethodDefinition(
                "GetCompoundKey",
                MethodAttributes.Private | MethodAttributes.Static,
                module.TypeSystem.String);
            var keyIl = getCompoundKey.Body.GetILProcessor();
            keyIl.Emit(OpCodes.Ldstr, "key");
            keyIl.Emit(OpCodes.Ret);
            script.Methods.Add(getCompoundKey);

            MethodReference namesGetItem = Method(namesClr, "get_Item", typeof(string));
            MethodReference namesSetItem = Method(
                namesClr, "set_Item", typeof(string), typeof(int));
            var spill = new MethodDefinition(
                "DictionaryCompoundSpill", MethodAttributes.Public, module.TypeSystem.Void);
            spill.Body.InitLocals = true;
            var spillReceiver = new VariableDefinition(namesType);
            var spillKey = new VariableDefinition(module.TypeSystem.String);
            spill.Body.Variables.Add(spillReceiver);
            spill.Body.Variables.Add(spillKey);
            var spi = spill.Body.GetILProcessor();
            spi.Emit(OpCodes.Ldarg_0);
            spi.Emit(OpCodes.Ldfld, names);
            spi.Emit(OpCodes.Stloc_0);
            spi.Emit(OpCodes.Call, getCompoundKey);
            spi.Emit(OpCodes.Stloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Ldloc_0);
            spi.Emit(OpCodes.Ldloc_1);
            spi.Emit(OpCodes.Callvirt, namesGetItem);
            spi.Emit(OpCodes.Ldc_I4_1);
            spi.Emit(OpCodes.Add);
            spi.Emit(OpCodes.Callvirt, namesSetItem);
            spi.Emit(OpCodes.Ret);
            script.Methods.Add(spill);

            MethodDefinition BuildIncrement(string name, bool postfix)
            {
                var increment = new MethodDefinition(
                    name, MethodAttributes.Public, module.TypeSystem.Int32);
                increment.Body.InitLocals = true;
                var key = new VariableDefinition(module.TypeSystem.String);
                var value = new VariableDefinition(module.TypeSystem.Int32);
                increment.Body.Variables.Add(key);
                increment.Body.Variables.Add(value);
                var ii = increment.Body.GetILProcessor();
                ii.Emit(OpCodes.Ldarg_0);
                ii.Emit(OpCodes.Ldfld, names);
                ii.Emit(OpCodes.Call, getCompoundKey);
                ii.Emit(OpCodes.Stloc_0);
                ii.Emit(OpCodes.Dup);
                ii.Emit(OpCodes.Ldloc_0);
                ii.Emit(OpCodes.Callvirt, namesGetItem);
                if (postfix)
                {
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                }
                else
                {
                    ii.Emit(OpCodes.Ldc_I4_1);
                    ii.Emit(OpCodes.Add);
                    ii.Emit(OpCodes.Stloc_1);
                    ii.Emit(OpCodes.Ldloc_0);
                    ii.Emit(OpCodes.Ldloc_1);
                }
                ii.Emit(OpCodes.Callvirt, namesSetItem);
                ii.Emit(OpCodes.Ldloc_1);
                ii.Emit(OpCodes.Ret);
                script.Methods.Add(increment);
                return increment;
            }

            BuildIncrement("DictionaryPrefixIncrement", postfix: false);
            BuildIncrement("DictionaryPostfixIncrement", postfix: true);
        }

        var replace = new MethodDefinition("Replace", MethodAttributes.Public, module.TypeSystem.Void);
        replace.Parameters.Add(new ParameterDefinition("lookup", ParameterAttributes.None, dictType));
        replace.Parameters.Add(new ParameterDefinition("seen", ParameterAttributes.None, setType));
        var ri = replace.Body.GetILProcessor();
        ri.Emit(OpCodes.Ldarg_0); ri.Emit(OpCodes.Ldarg_1); ri.Emit(OpCodes.Stfld, lookup);
        ri.Emit(OpCodes.Ldarg_0); ri.Emit(OpCodes.Ldarg_2); ri.Emit(OpCodes.Stfld, seen);
        ri.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var nearby = new MethodDefinition(
            "NearbyCustomComparer",
            MethodAttributes.Public,
            module.TypeSystem.Void);
        nearby.Parameters.Add(new ParameterDefinition(
            "comparer",
            ParameterAttributes.None,
            module.ImportReference(typeof(IEqualityComparer<int>))));
        nearby.Body.InitLocals = true;
        var unrelated = new VariableDefinition(dictType);
        nearby.Body.Variables.Add(unrelated);
        var ni = nearby.Body.GetILProcessor();
        ni.Emit(OpCodes.Ldarg_1);
        ni.Emit(OpCodes.Newobj, dictComparerCtor);
        ni.Emit(OpCodes.Stloc, unrelated);
        ni.Emit(OpCodes.Ldarg_0);
        ni.Emit(OpCodes.Newobj, dictDefaultCtor);
        ni.Emit(OpCodes.Stfld, lookup);
        ni.Emit(OpCodes.Ret);
        script.Methods.Add(nearby);

        if (flaw != CollectionFixtureFlaw.None)
        {
            var bad = new MethodDefinition("Bad", MethodAttributes.Public, module.TypeSystem.Void);
            ILProcessor bi = bad.Body.GetILProcessor();
            switch (flaw)
            {
                case CollectionFixtureFlaw.DictionaryLdflda:
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldflda, lookup); bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.SetLdflda:
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldflda, seen); bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.ConcreteDictionarySink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(dictType));
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup); bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.ConcreteProjectionSink:
                    bad.ReturnType = module.ImportReference(keysClr);
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                    bi.Emit(OpCodes.Ret);
                    script.Methods.Add(bad);
                    bad = null!;
                    break;
                case CollectionFixtureFlaw.CollectionsMarshal:
                    {
                        bad.Body.InitLocals = true;
                        var added = new VariableDefinition(module.TypeSystem.Boolean);
                        bad.Body.Variables.Add(added);
                        var marshal = typeof(CollectionsMarshal).GetMethods()
                            .Single(method => method.Name == "GetValueRefOrAddDefault" &&
                                method.GetGenericArguments().Length == 2)
                            .MakeGenericMethod(typeof(int), typeof(string));
                        bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup); bi.Emit(OpCodes.Ldc_I4_1);
                        bi.Emit(OpCodes.Ldloca, added); bi.Emit(OpCodes.Call, module.ImportReference(marshal));
                        bi.Emit(OpCodes.Pop);
                        break;
                    }
                case CollectionFixtureFlaw.CustomComparer:
                    bad.Parameters.Add(new ParameterDefinition(
                        "comparer",
                        ParameterAttributes.None,
                        module.ImportReference(typeof(IEqualityComparer<int>))));
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldarg_1);
                    bi.Emit(OpCodes.Newobj, dictComparerCtor); bi.Emit(OpCodes.Stfld, lookup);
                    break;
                case CollectionFixtureFlaw.UnsupportedMember:
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup); bi.Emit(OpCodes.Ldc_I4, 16);
                    bi.Emit(OpCodes.Callvirt, Method(dictClr, "EnsureCapacity", typeof(int)));
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.ObjectSink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(module.TypeSystem.Object));
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup); bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.ReferenceEqualsNull:
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup); bi.Emit(OpCodes.Ldnull);
                    bi.Emit(OpCodes.Call, module.ImportReference(typeof(object).GetMethod(
                        "ReferenceEquals", new[] { typeof(object), typeof(object) })!));
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.GetType:
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup);
                    bi.Emit(OpCodes.Callvirt, module.ImportReference(typeof(object).GetMethod("GetType")!));
                    bi.Emit(OpCodes.Pop);
                    break;
                case CollectionFixtureFlaw.SetObjectSink:
                    bad.Body.InitLocals = true;
                    bad.Body.Variables.Add(new VariableDefinition(module.TypeSystem.Object));
                    bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, seen); bi.Emit(OpCodes.Stloc_0);
                    break;
                case CollectionFixtureFlaw.MixedProjectionProducer:
                    {
                        bad.Parameters.Add(new ParameterDefinition(
                            "chooseWoven", ParameterAttributes.None, module.TypeSystem.Boolean));
                        bad.Parameters.Add(new ParameterDefinition(
                            "other", ParameterAttributes.None, dictType));
                        bad.Body.InitLocals = true;
                        var mixedKeys = new VariableDefinition(module.ImportReference(keysClr));
                        bad.Body.Variables.Add(mixedKeys);
                        var wovenPath = Instruction.Create(OpCodes.Ldarg_0);
                        var store = Instruction.Create(OpCodes.Stloc, mixedKeys);
                        bi.Emit(OpCodes.Ldarg_1); bi.Emit(OpCodes.Brtrue_S, wovenPath);
                        bi.Emit(OpCodes.Ldarg_2); bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                        bi.Emit(OpCodes.Br_S, store);
                        bi.Append(wovenPath); bi.Emit(OpCodes.Ldfld, lookup);
                        bi.Emit(OpCodes.Callvirt, Method(dictClr, "get_Keys"));
                        bi.Append(store);
                        bi.Emit(OpCodes.Ldloc, mixedKeys);
                        bi.Emit(OpCodes.Callvirt, Method(keysClr, "get_Count")); bi.Emit(OpCodes.Pop);
                        break;
                    }
                case CollectionFixtureFlaw.MixedDictionaryEnumeratorProducer:
                    {
                        bad.Parameters.Add(new ParameterDefinition(
                            "other", ParameterAttributes.None, dictType));
                        bad.Body.InitLocals = true;
                        var mixedEnumerator = new VariableDefinition(module.ImportReference(dictEnumClr));
                        bad.Body.Variables.Add(mixedEnumerator);
                        bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, lookup);
                        bi.Emit(OpCodes.Callvirt, Method(dictClr, "GetEnumerator"));
                        bi.Emit(OpCodes.Stloc, mixedEnumerator);
                        bi.Emit(OpCodes.Ldarg_1); bi.Emit(OpCodes.Callvirt, Method(dictClr, "GetEnumerator"));
                        bi.Emit(OpCodes.Stloc, mixedEnumerator);
                        bi.Emit(OpCodes.Ldloca, mixedEnumerator);
                        bi.Emit(OpCodes.Call, Method(dictEnumClr, "MoveNext")); bi.Emit(OpCodes.Pop);
                        break;
                    }
                case CollectionFixtureFlaw.MixedSetEnumeratorProducer:
                    {
                        bad.Parameters.Add(new ParameterDefinition(
                            "other", ParameterAttributes.None, setType));
                        bad.Body.InitLocals = true;
                        var mixedEnumerator = new VariableDefinition(module.ImportReference(setEnumClr));
                        bad.Body.Variables.Add(mixedEnumerator);
                        bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, seen);
                        bi.Emit(OpCodes.Callvirt, Method(setClr, "GetEnumerator"));
                        bi.Emit(OpCodes.Stloc, mixedEnumerator);
                        bi.Emit(OpCodes.Ldarg_1); bi.Emit(OpCodes.Callvirt, Method(setClr, "GetEnumerator"));
                        bi.Emit(OpCodes.Stloc, mixedEnumerator);
                        bi.Emit(OpCodes.Ldloca, mixedEnumerator);
                        bi.Emit(OpCodes.Call, Method(setEnumClr, "MoveNext")); bi.Emit(OpCodes.Pop);
                        break;
                    }
                case CollectionFixtureFlaw.MixedCompoundDictionaryLocal:
                    {
                        bad.Parameters.Add(new ParameterDefinition(
                            "other", ParameterAttributes.None, namesType));
                        bad.Body.InitLocals = true;
                        var receiver = new VariableDefinition(namesType);
                        bad.Body.Variables.Add(receiver);
                        bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, names); bi.Emit(OpCodes.Stloc, receiver);
                        bi.Emit(OpCodes.Ldarg_1); bi.Emit(OpCodes.Stloc, receiver);
                        bi.Emit(OpCodes.Ldloc, receiver); bi.Emit(OpCodes.Ldstr, "key");
                        bi.Emit(OpCodes.Ldloc, receiver); bi.Emit(OpCodes.Ldstr, "key");
                        bi.Emit(OpCodes.Callvirt, Method(namesClr, "get_Item", typeof(string)));
                        bi.Emit(OpCodes.Ldc_I4_1); bi.Emit(OpCodes.Add);
                        bi.Emit(OpCodes.Callvirt, Method(
                            namesClr, "set_Item", typeof(string), typeof(int)));
                        break;
                    }
                case CollectionFixtureFlaw.CompoundDictionaryLocalAddress:
                    {
                        bad.Body.InitLocals = true;
                        var receiver = new VariableDefinition(namesType);
                        bad.Body.Variables.Add(receiver);
                        bi.Emit(OpCodes.Ldarg_0); bi.Emit(OpCodes.Ldfld, names); bi.Emit(OpCodes.Stloc, receiver);
                        bi.Emit(OpCodes.Ldloca, receiver); bi.Emit(OpCodes.Pop);
                        bi.Emit(OpCodes.Ldloc, receiver); bi.Emit(OpCodes.Ldstr, "key");
                        bi.Emit(OpCodes.Ldloc, receiver); bi.Emit(OpCodes.Ldstr, "key");
                        bi.Emit(OpCodes.Callvirt, Method(namesClr, "get_Item", typeof(string)));
                        bi.Emit(OpCodes.Ldc_I4_1); bi.Emit(OpCodes.Add);
                        bi.Emit(OpCodes.Callvirt, Method(
                            namesClr, "set_Item", typeof(string), typeof(int)));
                        break;
                    }
            }
            if (bad is not null)
            {
                bi.Emit(OpCodes.Ret);
                script.Methods.Add(bad);
            }
        }

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        string dictionaryKeyTagJson = omitDictionaryKeyTag
            ? string.Empty
            : "\"keyTag\":" + dictionaryKeyTag + ",";
        string setElementTagJson = omitSetElementTag
            ? string.Empty
            : "\"elementTag\":" + setElementTag + ",";
        manifest.Fields.Add(new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + CollectionScriptFqn +
                "\",\"typeId\":1,\"fixedFields\":[],\"dynamicFields\":[" +
                "{\"name\":\"Lookup\",\"memberPath\":[\"Lookup\"],\"kind\":3,\"elementTag\":0," + dictionaryKeyTagJson +
                "\"valueTag\":" + dictionaryValueTag +
                ",\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Names\",\"memberPath\":[\"Names\"],\"kind\":3,\"elementTag\":0,\"keyTag\":13," +
                "\"valueTag\":1,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"AssetLookup\",\"memberPath\":[\"AssetLookup\"],\"kind\":3,\"elementTag\":0,\"keyTag\":1," +
                "\"valueTag\":17,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"NodeLookup\",\"memberPath\":[\"NodeLookup\"],\"kind\":3,\"elementTag\":0,\"keyTag\":1," +
                "\"valueTag\":18,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"CameraLookup\",\"memberPath\":[\"CameraLookup\"],\"kind\":3,\"elementTag\":0,\"keyTag\":1," +
                "\"valueTag\":18,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"AssetSet\",\"memberPath\":[\"AssetSet\"],\"kind\":4,\"elementTag\":17,\"keyTag\":0," +
                "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"NodeSet\",\"memberPath\":[\"NodeSet\"],\"kind\":4,\"elementTag\":18,\"keyTag\":0," +
                "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"CameraSet\",\"memberPath\":[\"CameraSet\"],\"kind\":4,\"elementTag\":18,\"keyTag\":0," +
                "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"Seen\",\"memberPath\":[\"Seen\"],\"kind\":4," + setElementTagJson + "\"keyTag\":0," +
                "\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}] }"
        });

        WriteSchema4FixtureAssembly(assembly, dll);
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    private static string BuildTier47MathCollectionFixtureAssembly(
        byte arrayElementTag = 8,
        byte listElementTag = 9,
        byte dictionaryKeyTag = 10,
        byte dictionaryValueTag = 11,
        byte setElementTag = 11)
    {
        var dir = Path.Combine(
            Path.GetTempPath(), "acacia-weaver-tier47-math-collections-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        var dll = Path.Combine(dir, "WeaveGame.dll");

        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(AppContext.BaseDirectory);
        var name = new AssemblyNameDefinition("WeaveGame", new Version(1, 0, 0, 0));
        using var assembly = AssemblyDefinition.CreateAssembly(
            name, "WeaveGame", new ModuleParameters { Kind = ModuleKind.Dll, AssemblyResolver = resolver });
        var module = assembly.MainModule;

        using var engine = AssemblyDefinition.ReadAssembly(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));
        var scriptBaseDefinition = engine.MainModule.GetType("Acacia.Engine.AcaciaScript");
        var scriptBaseCtor = module.ImportReference(scriptBaseDefinition.Methods.Single(
            method => method.IsConstructor && !method.IsStatic && method.Parameters.Count == 0));
        var script = new TypeDefinition(
            "Acacia.Weaver.TestFixtures",
            "SynthesizedMathCollectionScript",
            TypeAttributes.Public | TypeAttributes.Class | TypeAttributes.BeforeFieldInit,
            module.ImportReference(scriptBaseDefinition));
        module.Types.Add(script);

        Type vector2Clr = typeof(System.Numerics.Vector2);
        Type vector3Clr = typeof(System.Numerics.Vector3);
        Type vector4Clr = typeof(System.Numerics.Vector4);
        Type quaternionClr = typeof(System.Numerics.Quaternion);
        Type listClr = typeof(List<System.Numerics.Vector3>);
        Type dictionaryClr = typeof(Dictionary<System.Numerics.Vector4, System.Numerics.Quaternion>);
        Type setClr = typeof(HashSet<System.Numerics.Quaternion>);

        TypeReference vector2Type = module.ImportReference(vector2Clr);
        TypeReference vector3Type = module.ImportReference(vector3Clr);
        TypeReference vector4Type = module.ImportReference(vector4Clr);
        TypeReference quaternionType = module.ImportReference(quaternionClr);
        TypeReference listType = module.ImportReference(listClr);
        TypeReference dictionaryType = module.ImportReference(dictionaryClr);
        TypeReference setType = module.ImportReference(setClr);

        var vector2Array = new FieldDefinition(
            "V2Array", FieldAttributes.Public, new ArrayType(vector2Type));
        var vector3List = new FieldDefinition("V3List", FieldAttributes.Public, listType);
        var vector4ToQuaternion = new FieldDefinition(
            "V4ToQuaternion", FieldAttributes.Public, dictionaryType);
        var quaternionSet = new FieldDefinition("QuaternionSet", FieldAttributes.Public, setType);
        script.Fields.Add(vector2Array);
        script.Fields.Add(vector3List);
        script.Fields.Add(vector4ToQuaternion);
        script.Fields.Add(quaternionSet);

        var listCtor = module.ImportReference(listClr.GetConstructor(Type.EmptyTypes)!);
        var dictionaryCtor = module.ImportReference(dictionaryClr.GetConstructor(Type.EmptyTypes)!);
        var setCtor = module.ImportReference(setClr.GetConstructor(Type.EmptyTypes)!);
        var listAdd = module.ImportReference(listClr.GetMethod("Add", new[] { vector3Clr })!);
        var dictionarySetItem = module.ImportReference(
            dictionaryClr.GetProperty("Item")!.SetMethod!);
        var setAdd = module.ImportReference(setClr.GetMethod("Add", new[] { quaternionClr })!);

        var ctor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public | MethodAttributes.HideBySig |
            MethodAttributes.SpecialName | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void);
        var ci = ctor.Body.GetILProcessor();
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Ldc_I4_2);
        ci.Emit(OpCodes.Newarr, vector2Type);
        ci.Emit(OpCodes.Stfld, vector2Array);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, listCtor);
        ci.Emit(OpCodes.Stfld, vector3List);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, dictionaryCtor);
        ci.Emit(OpCodes.Stfld, vector4ToQuaternion);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Newobj, setCtor);
        ci.Emit(OpCodes.Stfld, quaternionSet);
        ci.Emit(OpCodes.Ldarg_0);
        ci.Emit(OpCodes.Call, scriptBaseCtor);
        ci.Emit(OpCodes.Ret);
        script.Methods.Add(ctor);

        var exercise = new MethodDefinition(
            "Exercise", MethodAttributes.Public, module.TypeSystem.Void);
        exercise.Body.InitLocals = true;
        var vector2 = new VariableDefinition(vector2Type);
        var vector3 = new VariableDefinition(vector3Type);
        var vector4 = new VariableDefinition(vector4Type);
        var quaternion = new VariableDefinition(quaternionType);
        exercise.Body.Variables.Add(vector2);
        exercise.Body.Variables.Add(vector3);
        exercise.Body.Variables.Add(vector4);
        exercise.Body.Variables.Add(quaternion);
        var ei = exercise.Body.GetILProcessor();
        foreach ((VariableDefinition local, TypeReference localType) in new[]
        {
            (vector2, vector2Type),
            (vector3, vector3Type),
            (vector4, vector4Type),
            (quaternion, quaternionType),
        })
        {
            ei.Emit(OpCodes.Ldloca, local);
            ei.Emit(OpCodes.Initobj, localType);
        }

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldc_I4_0);
        ei.Emit(OpCodes.Ldelem_Any, vector2Type);
        ei.Emit(OpCodes.Pop);
        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldc_I4_1);
        ei.Emit(OpCodes.Ldloc, vector2);
        ei.Emit(OpCodes.Stelem_Any, vector2Type);
        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector2Array);
        ei.Emit(OpCodes.Ldlen);
        ei.Emit(OpCodes.Conv_I4);
        ei.Emit(OpCodes.Pop);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector3List);
        ei.Emit(OpCodes.Ldloc, vector3);
        ei.Emit(OpCodes.Callvirt, listAdd);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, vector4ToQuaternion);
        ei.Emit(OpCodes.Ldloc, vector4);
        ei.Emit(OpCodes.Ldloc, quaternion);
        ei.Emit(OpCodes.Callvirt, dictionarySetItem);

        ei.Emit(OpCodes.Ldarg_0);
        ei.Emit(OpCodes.Ldfld, quaternionSet);
        ei.Emit(OpCodes.Ldloc, quaternion);
        ei.Emit(OpCodes.Callvirt, setAdd);
        ei.Emit(OpCodes.Pop);
        ei.Emit(OpCodes.Ret);
        script.Methods.Add(exercise);

        var replace = new MethodDefinition(
            "Replace", MethodAttributes.Public, module.TypeSystem.Void);
        var ri = replace.Body.GetILProcessor();
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Ldc_I4_1);
        ri.Emit(OpCodes.Newarr, vector2Type);
        ri.Emit(OpCodes.Stfld, vector2Array);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, listCtor);
        ri.Emit(OpCodes.Stfld, vector3List);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, dictionaryCtor);
        ri.Emit(OpCodes.Stfld, vector4ToQuaternion);
        ri.Emit(OpCodes.Ldarg_0);
        ri.Emit(OpCodes.Newobj, setCtor);
        ri.Emit(OpCodes.Stfld, quaternionSet);
        ri.Emit(OpCodes.Ret);
        script.Methods.Add(replace);

        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        module.Types.Add(manifest);
        manifest.Fields.Add(new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal |
            FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant =
                "{\"schemaVersion\":3,\"types\":[{\"fullName\":\"" + MathCollectionScriptFqn +
                "\",\"typeId\":1,\"fixedFields\":[],\"dynamicFields\":[" +
                "{\"name\":\"V2Array\",\"memberPath\":[\"V2Array\"],\"kind\":1,\"elementTag\":" + arrayElementTag +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"V3List\",\"memberPath\":[\"V3List\"],\"kind\":2,\"elementTag\":" + listElementTag +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"V4ToQuaternion\",\"memberPath\":[\"V4ToQuaternion\"],\"kind\":3,\"elementTag\":0,\"keyTag\":" +
                dictionaryKeyTag + ",\"valueTag\":" + dictionaryValueTag +
                ",\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
                "{\"name\":\"QuaternionSet\",\"memberPath\":[\"QuaternionSet\"],\"kind\":4,\"elementTag\":" + setElementTag +
                ",\"keyTag\":0,\"valueTag\":0,\"hasInitializer\":true,\"defaultValue\":[],\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}] }"
        });

        WriteSchema4FixtureAssembly(assembly, dll);
        File.Copy(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"),
            Path.Combine(dir, "Acacia.Engine.dll"));
        return dll;
    }

    private static string StageAggregateCompilerFixture(string manifestJson)
    {
        manifestJson = WithSchema4Aliases(manifestJson);
        string dll = StageFixture();
        string pdb = Path.ChangeExtension(dll, ".pdb");
        File.Delete(pdb);
        using var assembly = AssemblyDefinition.ReadAssembly(
            dll,
            new ReaderParameters
            {
                InMemory = true,
                AssemblyResolver = new DefaultAssemblyResolver(),
            });
        ModuleDefinition module = assembly.MainModule;
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object);
        manifest.Fields.Add(new FieldDefinition(
            "Json",
            FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal |
            FieldAttributes.HasDefault,
            module.TypeSystem.String)
        {
            Constant = manifestJson,
        });
        module.Types.Add(manifest);
        WriteSchema4FixtureAssembly(assembly, dll);
        return dll;
    }

    private static string AggregateCollectionManifest(string flaw = "")
    {
        string valueLayout = flaw switch
        {
            "missing" => "[]",
            "path" => "[{\"path\":\"Missing\",\"tag\":1}]",
            "tag" => "[{\"path\":\"Count\",\"tag\":0}]",
            _ => "[{\"path\":\"Count\",\"tag\":1}," +
                 "{\"path\":\"Name\",\"tag\":13}," +
                 "{\"path\":\"Point\",\"tag\":8}]",
        };
        string keyLayout = "[{\"path\":\"Code\",\"tag\":1}," +
                           "{\"path\":\"_weight\",\"tag\":0}]";
        return
            "{\"schemaVersion\":3,\"types\":[{" +
            "\"fullName\":\"" + AggregateCollectionScriptFqn + "\"," +
            "\"typeId\":1," +
            "\"fixedFields\":[],\"dynamicFields\":[" +
            "{\"name\":\"Values\",\"memberPath\":[\"Values\"],\"kind\":1," +
            "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":" + valueLayout + ",\"keyLayout\":[],\"valueLayout\":[]}," +
            "{\"name\":\"Items\",\"memberPath\":[\"Items\"],\"kind\":2," +
            "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":" + valueLayout + ",\"keyLayout\":[],\"valueLayout\":[]}," +
            "{\"name\":\"ByKey\",\"memberPath\":[\"ByKey\"],\"kind\":3," +
            "\"elementTag\":0,\"keyTag\":19,\"valueTag\":1," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":[],\"keyLayout\":" + keyLayout + ",\"valueLayout\":[]}," +
            "{\"name\":\"ByValue\",\"memberPath\":[\"ByValue\"],\"kind\":3," +
            "\"elementTag\":0,\"keyTag\":1,\"valueTag\":19," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":" + valueLayout + "}," +
            "{\"name\":\"NodesByKey\",\"memberPath\":[\"NodesByKey\"],\"kind\":3," +
            "\"elementTag\":0,\"keyTag\":19,\"valueTag\":18," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":[],\"keyLayout\":" + keyLayout + ",\"valueLayout\":[]}," +
            "{\"name\":\"NodesById\",\"memberPath\":[\"NodesById\"],\"kind\":3," +
            "\"elementTag\":0,\"keyTag\":1,\"valueTag\":18," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}," +
            "{\"name\":\"Keys\",\"memberPath\":[\"Keys\"],\"kind\":4," +
            "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":[]," +
            "\"elementLayout\":" + keyLayout + ",\"keyLayout\":[],\"valueLayout\":[]}]," +
            "\"aggregateFields\":[]}]}";
    }

    private static string AggregateIntermediateCollectionManifest()
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + AggregateIntermediateCollectionScriptFqn + "\"," +
           "\"typeId\":1," +
           "\"fixedFields\":[],\"dynamicFields\":[{" +
           "\"name\":\"Values\",\"memberPath\":[\"Values\"],\"kind\":2," +
           "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0," +
           "\"hasInitializer\":true,\"defaultValue\":[]," +
           "\"elementLayout\":[{\"path\":\"Nested.Value\",\"tag\":1}]," +
           "\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}";

    private static string AggregateNestedGenericManifest(string diagnosticTypeName)
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + AggregateNestedGenericScriptFqn + "\"," +
           "\"typeId\":1," +
           "\"fixedFields\":[{\"name\":\"Settings._outer\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Settings\",\"_outer\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
           "\"dynamicFields\":[{\"name\":\"Settings._inner\"," +
           "\"memberPath\":[\"Settings\",\"_inner\"],\"kind\":0," +
           "\"elementTag\":0,\"keyTag\":0,\"valueTag\":13," +
           "\"hasInitializer\":true,\"defaultValue\":null," +
           "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}]," +
           "\"aggregateFields\":[{\"name\":\"Settings\"," +
           "\"memberPath\":[\"Settings\"],\"typeName\":\"" + diagnosticTypeName + "\"," +
           "\"isValueType\":false}]}]}";

    private static string AggregateCtorManifest()
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + AggregateCtorScriptFqn + "\",\"typeId\":1," +
           "\"fixedFields\":[" +
           "{\"name\":\"Top.Value\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Top\",\"Value\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
           "{\"name\":\"Root.Nested.Value\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Root\",\"Nested\",\"Value\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
           "\"dynamicFields\":[{\"name\":\"Items\",\"memberPath\":[\"Items\"]," +
           "\"kind\":2,\"elementTag\":19,\"keyTag\":0,\"valueTag\":0," +
           "\"hasInitializer\":true,\"defaultValue\":[]," +
           "\"elementLayout\":[{\"path\":\"Value\",\"tag\":1}]," +
           "\"keyLayout\":[],\"valueLayout\":[]}]," +
           "\"aggregateFields\":[" +
           "{\"name\":\"Top\",\"memberPath\":[\"Top\"]," +
           "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorState\"," +
           "\"isValueType\":true}," +
           "{\"name\":\"Root\",\"memberPath\":[\"Root\"]," +
           "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorContainer\"," +
           "\"isValueType\":false}," +
           "{\"name\":\"Root.Nested\",\"memberPath\":[\"Root\",\"Nested\"]," +
           "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorState\"," +
           "\"isValueType\":true}]}]}";

    private static string AggregateSharedRootManifest(bool incompatible)
    {
        string first = AggregateSharedRootTypeManifest(
            AggregateSharedRootScriptAFqn,
            includePadding: false,
            typeId: 1);
        string second = AggregateSharedRootTypeManifest(
            AggregateSharedRootScriptBFqn,
            includePadding: incompatible,
            typeId: 2);
        return "{\"schemaVersion\":3,\"types\":[" + first + "," + second + "]}";
    }

    private static string AggregateSharedRootTypeManifest(
        string fullName,
        bool includePadding,
        ulong typeId)
    {
        string padding = includePadding
            ? "{\"name\":\"Padding\",\"rustType\":\"test\"," +
              "\"memberPath\":[\"Padding\"],\"size\":4,\"align\":4," +
              "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            : string.Empty;
        return "{\"fullName\":\"" + fullName + "\",\"typeId\":" + typeId + "," +
               "\"fixedFields\":[" + padding +
               "{\"name\":\"Settings.Value\",\"rustType\":\"test\"," +
               "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4," +
               "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
               "\"dynamicFields\":[],\"aggregateFields\":[{" +
               "\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
               "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateSharedState\"," +
               "\"isValueType\":false}]}";
    }

    private static string AggregateHiddenManifest(
        string fullName = AggregateHiddenScriptFqn,
        string aggregateTypeName = "Acacia.Weaver.TestFixtures.AggregateHiddenDerived")
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + fullName + "\",\"typeId\":1," +
           "\"fixedFields\":[{\"name\":\"Settings.Value\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
           "\"dynamicFields\":[],\"aggregateFields\":[{" +
           "\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
           "\"typeName\":\"" + aggregateTypeName + "\"," +
           "\"isValueType\":false}]}]}";

    private static string MalformedSchema4Manifest(string flaw)
    {
        string aggregateCollection = AggregateCollectionManifest();
        return flaw switch
        {
            "root_extra" => aggregateCollection.Replace(
                "{\"schemaVersion\":3,",
                "{\"schemaVersion\":3,\"extra\":0,",
                StringComparison.Ordinal),
            "byte_overflow" => aggregateCollection.Replace(
                "\"elementTag\":19",
                "\"elementTag\":256",
                StringComparison.Ordinal),
            "dot_member" => AggregateRootManifest().Replace(
                "\"memberPath\":[\"Settings\",\"Nested\",\"Number\"]",
                "\"memberPath\":[\"Settings\",\"Nested.Number\"]",
                StringComparison.Ordinal),
            "duplicate_layout" => aggregateCollection.Replace(
                "{\"path\":\"_weight\",\"tag\":0}",
                "{\"path\":\"Code\",\"tag\":0}",
                StringComparison.Ordinal),
            "prefix_layout" => aggregateCollection.Replace(
                "{\"path\":\"_weight\",\"tag\":0}",
                "{\"path\":\"Code.Child\",\"tag\":0}",
                StringComparison.Ordinal),
            "nonaggregate_layout" => aggregateCollection.Replace(
                "\"elementTag\":19",
                "\"elementTag\":1",
                StringComparison.Ordinal),
            "aggregate_empty" => AggregateCollectionManifest("missing"),
            "reference_key" => aggregateCollection.Replace(
                "\"keyTag\":19",
                "\"keyTag\":17",
                StringComparison.Ordinal),
            "aggregate_scalar" => AggregateRootManifest().Replace(
                "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
                "\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":19",
                StringComparison.Ordinal),
            _ => throw new InvalidOperationException(flaw),
        };
    }

    private static string AggregateRootManifest(string fullName = AggregateRootScriptFqn)
    {
        const string emptyLayouts =
            "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]";
        return
            "{\"schemaVersion\":3,\"types\":[{" +
            "\"fullName\":\"" + fullName + "\"," +
            "\"typeId\":1," +
            "\"fixedFields\":[" +
            "{\"name\":\"Settings._secret\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"_secret\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
            "{\"name\":\"Settings.Nested._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\"_value\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
            "{\"name\":\"Settings.Nested.Number\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\"Number\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
            "{\"name\":\"Settings.Box._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Box\",\"_value\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
            "{\"name\":\"Settings.StructBox.Value\"," +
            "\"rustType\":\"test\"," +
            "\"memberPath\":[\"Settings\",\"StructBox\",\"Value\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
            "\"dynamicFields\":[" +
            "{\"name\":\"Settings.Samples\",\"memberPath\":[\"Settings\",\"Samples\"]," +
            "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":null," + emptyLayouts + "}," +
            "{\"name\":\"Settings.Labels\",\"memberPath\":[\"Settings\",\"Labels\"]," +
            "\"kind\":2,\"elementTag\":13,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":null," + emptyLayouts + "}," +
            "{\"name\":\"Settings.Names\",\"memberPath\":[\"Settings\",\"Names\"]," +
            "\"kind\":3,\"elementTag\":0,\"keyTag\":1,\"valueTag\":13," +
            "\"hasInitializer\":true,\"defaultValue\":null," + emptyLayouts + "}," +
            "{\"name\":\"Settings.Seen\",\"memberPath\":[\"Settings\",\"Seen\"]," +
            "\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":true,\"defaultValue\":null," + emptyLayouts + "}]," +
            "\"aggregateFields\":[" +
            "{\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateRoot\",\"isValueType\":false}," +
            "{\"name\":\"Settings.Nested\",\"memberPath\":[\"Settings\",\"Nested\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\",\"isValueType\":true}," +
            "{\"name\":\"Settings.Box\",\"memberPath\":[\"Settings\",\"Box\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateBox<System.Int32>\",\"isValueType\":false}," +
            "{\"name\":\"Settings.StructBox\",\"memberPath\":[\"Settings\",\"StructBox\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateStructBox<System.Int32>\"," +
            "\"isValueType\":true}]}]}";
    }

    private static string AggregateStructRootManifest()
    {
        const string emptyLayouts =
            "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]";
        return
            "{\"schemaVersion\":3,\"types\":[{" +
            "\"fullName\":\"" + AggregateStructRootScriptFqn + "\"," +
            "\"typeId\":1," +
            "\"fixedFields\":[" +
            "{\"name\":\"Settings._secret\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"_secret\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0}," +
            "{\"name\":\"Settings.Nested._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\"_value\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0}," +
            "{\"name\":\"Settings.Nested.Number\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\"Number\"]," +
            "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0}]," +
            "\"dynamicFields\":[{" +
            "\"name\":\"Settings.Samples\",\"memberPath\":[\"Settings\",\"Samples\"]," +
            "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0," +
            "\"hasInitializer\":false,\"defaultValue\":null," + emptyLayouts + "}]," +
            "\"aggregateFields\":[" +
            "{\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateStructRoot\",\"isValueType\":true}," +
            "{\"name\":\"Settings.Nested\",\"memberPath\":[\"Settings\",\"Nested\"]," +
            "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\"," +
            "\"isValueType\":true}]}]}";
    }

    private static string PrivateCtorAggregateRootManifest()
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + PrivateCtorAggregateRootScriptFqn + "\"," +
           "\"typeId\":1," +
           "\"fixedFields\":[{\"name\":\"Settings.Value\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}]," +
           "\"dynamicFields\":[],\"aggregateFields\":[{" +
           "\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
           "\"typeName\":\"Acacia.Weaver.TestFixtures.PrivateCtorAggregateRoot\"," +
           "\"isValueType\":false}]}]}";

    private static string AggregateInheritedRootManifest()
        => "{\"schemaVersion\":3,\"types\":[{" +
           "\"fullName\":\"" + AggregateInheritedRootScriptFqn + "\"," +
           "\"typeId\":1," +
           "\"fixedFields\":[" +
           "{\"name\":\"Settings._baseValue\",\"rustType\":\"test\"," +
           "\"memberPath\":[\"Settings\",\"_baseValue\"],\"size\":4,\"align\":4," +
           "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}," +
           "{\"name\":\"Settings.Own\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Own\"]," +
           "\"size\":4,\"align\":4,\"typeTag\":1," +
           "\"hasInitializer\":true,\"defaultValue\":0}]," +
           "\"dynamicFields\":[],\"aggregateFields\":[{" +
           "\"name\":\"Settings\",\"memberPath\":[\"Settings\"]," +
           "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateDerived\"," +
           "\"isValueType\":false}]}]}";

    private static List<string> NonEmptyLines(string path) =>
        File.ReadAllLines(path).Where(l => l.Trim().Length > 0).ToList();

    private static int CountCalls(IEnumerable<Instruction> body, string methodName) =>
        body.Count(i =>
            (i.OpCode == OpCodes.Call || i.OpCode == OpCodes.Callvirt) &&
            i.Operand is MethodReference reference && reference.Name == methodName);

    private static int CountCallsContaining(IEnumerable<Instruction> body, string methodNamePart) =>
        body.Count(i =>
            (i.OpCode == OpCodes.Call || i.OpCode == OpCodes.Callvirt) &&
            i.Operand is MethodReference reference &&
            reference.Name.Contains(methodNamePart, StringComparison.Ordinal));

    private static bool IsAggregateCtorStateNewobj(Instruction instruction) =>
        instruction.OpCode == OpCodes.Newobj &&
        instruction.Operand is MethodReference constructor &&
        constructor.DeclaringType.FullName.EndsWith(
            "AggregateCtorState", StringComparison.Ordinal) &&
        constructor.Parameters.Count == 0;

    private static bool HasLdcI8(IEnumerable<Instruction> body, long value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I8 && i.Operand is long operand && operand == value);

    private static bool HasLdcI4(IEnumerable<Instruction> body, int value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I4 && i.Operand is int operand && operand == value);
}
