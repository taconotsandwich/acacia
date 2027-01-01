using System.Text.Json.Nodes;
using Acacia.Shared;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private static object CaptureReferenceGraph(object root)
    {
        Type graphType = typeof(Acacia.Engine.AcaciaScript).Assembly.GetType(
            "Acacia.Engine.ScriptReferenceGraphCapture",
            throwOnError: true
        )!;
        object graph = Activator.CreateInstance(
            graphType,
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
            binder: null,
            args: new object[] { 1UL, 0UL },
            culture: null
        )!;
        return graphType
            .GetMethod("Capture", System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic)!
            .Invoke(graph, new[] { root })!;
    }

    private static Dictionary<string, byte[]> CapturedDynamicPayloads(object capturedNode)
    {
        Array fields = (Array)capturedNode.GetType().GetProperty("DynamicFields")!.GetValue(capturedNode)!;
        var payloads = new Dictionary<string, byte[]>(StringComparer.Ordinal);
        uint previousFieldId = 0;
        foreach (object field in fields)
        {
            Type fieldType = field.GetType();
            uint fieldId = (uint)fieldType.GetProperty("FieldId")!.GetValue(field)!;
            string name = (string)fieldType.GetProperty("FieldName")!.GetValue(field)!;
            byte[] data = (byte[])fieldType.GetProperty("Data")!.GetValue(field)!;
            Assert.True(fieldId > previousFieldId);
            Assert.True(payloads.TryAdd(name, data));
            previousFieldId = fieldId;
        }
        return payloads;
    }

    private static string WithStrictSchema(string json)
    {
        JsonObject root = JsonNode.Parse(json)!.AsObject();
        root["referenceTypes"] ??= new JsonArray();
        foreach (JsonNode? typeNode in root["types"]!.AsArray().Concat(root["referenceTypes"]!.AsArray()))
        {
            JsonObject type = typeNode!.AsObject();
            AddFieldContractDefaults(type, "fixedFields");
            AddFieldContractDefaults(type, "dynamicFields");
            foreach (JsonNode? fieldNode in type["dynamicFields"]?.AsArray() ?? new JsonArray())
            {
                JsonObject field = fieldNode!.AsObject();
                field["referenceContract"] ??= null;
                AddLayoutContractDefaults(field, "elementLayout");
                AddLayoutContractDefaults(field, "keyLayout");
                AddLayoutContractDefaults(field, "valueLayout");
            }
        }
        return root.ToJsonString();

        static void AddFieldContractDefaults(JsonObject type, string property)
        {
            foreach (JsonNode? fieldNode in type[property]?.AsArray() ?? new JsonArray())
            {
                JsonObject field = fieldNode!.AsObject();
                if (property is "fixedFields" or "dynamicFields")
                {
                    field["replicated"] ??= false;
                    field["predict"] ??= false;
                    field["interpolate"] ??= false;
                }
                if (property is "fixedFields")
                    field["referenceContract"] ??= null;
            }
        }

        static void AddLayoutContractDefaults(JsonObject field, string property)
        {
            foreach (JsonNode? leafNode in field[property]?.AsArray() ?? new JsonArray())
            {
                leafNode!.AsObject()["referenceContract"] ??= null;
            }
        }
    }

    private static string WithCanonicalScriptTypeId(string json, string fullName)
    {
        JsonObject root = JsonNode.Parse(json)!.AsObject();
        JsonObject type = root["types"]!
            .AsArray()
            .Select(node => node!.AsObject())
            .Single(candidate => candidate["fullName"]!.GetValue<string>() == fullName);
        type["typeId"] = JsonValue.Create(XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fullName)));
        return root.ToJsonString();
    }

    private static void WriteFixtureAssembly(AssemblyDefinition assembly, string path)
    {
        TypeDefinition? manifest = assembly.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        FieldDefinition? json = manifest?.Fields.FirstOrDefault(field => field.Name == "Json" && field.IsLiteral);
        if (json?.Constant is string text)
        {
            json.Constant = WithStrictSchema(text);
            AddWovenLayoutPlaceholders(assembly.MainModule, (string)json.Constant);
        }
        assembly.Write(path);
    }

    private static void AddWovenLayoutPlaceholders(ModuleDefinition module, string manifestJson)
    {
        if (
            module.GetType("Acacia.Engine.ScriptRegistration") is not null
            || module.GetType("Acacia.Engine.GeneratedReferenceFactoryRegistration") is not null
        )
            return;
        JsonObject root = JsonNode.Parse(manifestJson)!.AsObject();
        ulong[] scriptTypeIds = root["types"]!
            .AsArray()
            .Select(type => type!["typeId"]!.GetValue<ulong>())
            .Order()
            .ToArray();
        ulong[] referenceTypeIds = (root["referenceTypes"]?.AsArray() ?? new JsonArray())
            .Select(type => type!["typeId"]!.GetValue<ulong>())
            .Order()
            .ToArray();
        AddOwner("ScriptRegistration", scriptTypeIds);
        AddOwner("GeneratedReferenceFactoryRegistration", referenceTypeIds);

        void AddOwner(string name, IReadOnlyList<ulong> typeIds)
        {
            if (typeIds.Count == 0)
                return;
            var owner = new TypeDefinition(
                "Acacia.Engine",
                name,
                TypeAttributes.Class | TypeAttributes.Abstract | TypeAttributes.Sealed,
                module.TypeSystem.Object
            );
            module.Types.Add(owner);
            foreach (ulong typeId in typeIds)
            {
                var getter = new MethodDefinition(
                    $"get_Type_{typeId:X16}",
                    MethodAttributes.Assembly
                        | MethodAttributes.Static
                        | MethodAttributes.HideBySig
                        | MethodAttributes.SpecialName,
                    module.TypeSystem.UInt64
                );
                ILProcessor il = getter.Body.GetILProcessor();
                il.Emit(OpCodes.Ldc_I4_0);
                il.Emit(OpCodes.Conv_U8);
                il.Emit(OpCodes.Ret);
                owner.Methods.Add(getter);
                owner.Properties.Add(
                    new PropertyDefinition($"Type_{typeId:X16}", PropertyAttributes.None, module.TypeSystem.UInt64)
                    {
                        GetMethod = getter,
                    }
                );
            }
        }
    }

    private static void ReplaceManifestJsonRaw(string path, string manifestJson)
    {
        using var assembly = AssemblyDefinition.ReadAssembly(path, new ReaderParameters { InMemory = true });
        TypeDefinition manifest = assembly.MainModule.GetType("Acacia.Generated.EcsFieldManifest");
        FieldDefinition json = manifest.Fields.Single(field => field.Name == "Json" && field.IsLiteral);
        json.Constant = manifestJson;
        assembly.Write(path);
    }

    private const string ReferenceContractType = "Acacia.Weaver.TestFixtures.IReferencePayload";
    private const string ReferenceImplementationType = "Acacia.Weaver.TestFixtures.ReferencePayload";
    private const string ReferenceScriptType = "Acacia.Weaver.TestFixtures.ReferenceScript";
    private const string StatefulReferenceImplementationType = "Acacia.Weaver.TestFixtures.StatefulReferencePayload";
    private const string UnrelatedReferenceImplementationType = "Acacia.Weaver.TestFixtures.UnrelatedReferencePayload";
    private const string AddressReferenceImplementationType = "Acacia.Weaver.TestFixtures.AddressReferencePayload";
    private const string ForgedReferenceImplementationType = "Acacia.Weaver.TestFixtures.ForgedReferencePayload";

    private static JsonObject ReferenceContractJson(string implementationType = ReferenceImplementationType)
    {
        ulong typeId = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(implementationType));
        return new JsonObject
        {
            ["declaredType"] = ReferenceContractType,
            ["implementers"] = new JsonArray
            {
                new JsonObject { ["fullName"] = implementationType, ["typeId"] = JsonValue.Create(typeId) },
            },
        };
    }

    private static void AddReferenceImplementationType(
        JsonObject root,
        string implementationType = ReferenceImplementationType
    )
    {
        ulong typeId = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(implementationType));
        root["referenceTypes"]!
            .AsArray()
            .Add(
                new JsonObject
                {
                    ["fullName"] = implementationType,
                    ["typeId"] = JsonValue.Create(typeId),
                    ["factoryEligible"] = true,
                    ["fixedFields"] = new JsonArray(),
                    ["dynamicFields"] = new JsonArray(),
                    ["aggregateFields"] = new JsonArray(),
                }
            );
    }

    private static string DirectReferenceManifest()
    {
        var root = new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray
            {
                new JsonObject
                {
                    ["fullName"] = ReferenceScriptType,
                    ["typeId"] = 1,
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
                ["typeName"] = "Acacia.Weaver.TestFixtures.ReferenceHolder",
                ["isValueType"] = true,
            },
        };
        return root.ToJsonString();
    }

    private static string StatefulReferenceManifest()
    {
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject scriptField = root["types"]![0]!["fixedFields"]![0]!.AsObject();
        scriptField["referenceContract"] = ReferenceContractJson(StatefulReferenceImplementationType);
        ulong typeId = XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(StatefulReferenceImplementationType));
        root["referenceTypes"] = new JsonArray
        {
            new JsonObject
            {
                ["fullName"] = StatefulReferenceImplementationType,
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
                        ["defaultValue"] = 7,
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
                        ["referenceContract"] = ReferenceContractJson(StatefulReferenceImplementationType),
                    },
                },
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            },
        };
        return root.ToJsonString();
    }

    private static string GenericClosedReferenceManifest() =>
        GenericReferenceManifest(("System.Int32", 1, 4, 4), ("System.Int64", 4, 8, 8));

    /// <summary>
    /// The reference manifest of <c>GenericReferencePayload</c> closed over each argument,
    /// whose <c>Value</c> field has that argument's tag, size and alignment.
    /// </summary>
    private static string GenericReferenceManifest(
        params (string Argument, byte Tag, int Size, int Align)[] constructions
    )
    {
        string[] fullNames = constructions
            .Select(construction => $"Acacia.Weaver.TestFixtures.GenericReferencePayload<{construction.Argument}>")
            .ToArray();
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(fullNames);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] = contract.DeepClone();
        root["referenceTypes"] = new JsonArray(
            constructions
                .Select((construction, index) => (JsonNode)GenericReferenceType(fullNames[index], construction))
                .ToArray()
        );
        return root.ToJsonString();

        static JsonObject GenericReferenceType(
            string fullName,
            (string Argument, byte Tag, int Size, int Align) construction
        ) =>
            new()
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fullName))),
                ["factoryEligible"] = true,
                ["fixedFields"] = new JsonArray(
                    FixedField("Value", construction.Tag, construction.Size, construction.Align, hasInitializer: true),
                    FixedField("Tail", 1, 4, 4, hasInitializer: true)
                ),
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            };
    }

    private static string NestedGenericReferenceManifest()
    {
        const string nestedType =
            "Acacia.Weaver.TestFixtures.GenericReferenceContainer<System.Int32>.Payload<Acacia.Weaver.TestFixtures."
            + "GenericReferencePayload<System.Int64>>";
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(nestedType);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] = contract.DeepClone();
        root["referenceTypes"] = new JsonArray(
            new JsonObject
            {
                ["fullName"] = nestedType,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(nestedType))),
                ["factoryEligible"] = true,
                ["fixedFields"] = new JsonArray(FixedField("Count", 1, 4, 4, hasInitializer: true)),
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            }
        );
        return root.ToJsonString();
    }

    private static string InheritedReferenceManifest()
    {
        const string typeA = "Acacia.Weaver.TestFixtures.InheritedReferenceA";
        const string typeB = "Acacia.Weaver.TestFixtures.InheritedReferenceB";
        const string concreteBase = "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceBase";
        const string concreteDerived = "Acacia.Weaver.TestFixtures.ConcreteInheritedReferenceDerived";
        JsonObject root = JsonNode.Parse(DirectReferenceManifest())!.AsObject();
        JsonObject contract = ReferenceContractFor(typeA, typeB, concreteBase, concreteDerived);
        root["types"]![0]!["fixedFields"]![0]!["referenceContract"] = contract.DeepClone();
        root["referenceTypes"] = new JsonArray(
            Concrete(concreteBase, derived: false),
            Concrete(concreteDerived, derived: true),
            Descendant(typeA, "ACount", 1, 4, 4),
            Descendant(typeB, "BCount", 4, 8, 8)
        );
        return root.ToJsonString();

        JsonObject Descendant(string fullName, string leafName, byte leafTag, int leafSize, int leafAlign) =>
            new()
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fullName))),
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
                        ["referenceContract"] = contract.DeepClone(),
                    },
                    FixedField(leafName, leafTag, leafSize, leafAlign, hasInitializer: true)
                ),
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
                        ["referenceContract"] = contract.DeepClone(),
                        ["elementLayout"] = new JsonArray(),
                        ["keyLayout"] = new JsonArray(),
                        ["valueLayout"] = new JsonArray(),
                    }
                ),
                ["aggregateFields"] = new JsonArray(
                    new JsonObject
                    {
                        ["name"] = "BaseHolder",
                        ["memberPath"] = new JsonArray("BaseHolder"),
                        ["typeName"] = "Acacia.Weaver.TestFixtures.ReferenceHolder",
                        ["isValueType"] = true,
                    }
                ),
            };

        static JsonObject Concrete(string fullName, bool derived)
        {
            JsonArray fields = new(FixedField("SharedCount", 1, 4, 4, hasInitializer: true));
            if (derived)
                fields.Add(FixedField("DerivedCount", 4, 8, 8, hasInitializer: true));
            return new JsonObject
            {
                ["fullName"] = fullName,
                ["typeId"] = JsonValue.Create(XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fullName))),
                ["factoryEligible"] = true,
                ["fixedFields"] = fields,
                ["dynamicFields"] = new JsonArray(),
                ["aggregateFields"] = new JsonArray(),
            };
        }
    }

    private static JsonObject ReferenceContractFor(params string[] implementers) =>
        new()
        {
            ["declaredType"] = ReferenceContractType,
            ["implementers"] = new JsonArray(
                implementers
                    .OrderBy(fullName => fullName, StringComparer.Ordinal)
                    .Select(fullName =>
                        (JsonNode)
                            new JsonObject
                            {
                                ["fullName"] = fullName,
                                ["typeId"] = JsonValue.Create(
                                    XxHash64.Hash(System.Text.Encoding.UTF8.GetBytes(fullName))
                                ),
                            }
                    )
                    .ToArray()
            ),
        };

    private static JsonObject FixedField(string name, byte tag, int size, int align, bool hasInitializer) =>
        new()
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
            ["referenceContract"] = null,
        };

    private static JsonObject DynamicString(string name) =>
        new()
        {
            ["name"] = name,
            ["memberPath"] = new JsonArray(name),
            ["kind"] = 0,
            ["valueTag"] = 16,
            ["elementTag"] = 0,
            ["keyTag"] = 0,
            ["hasInitializer"] = true,
            ["defaultValue"] = null,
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
            JsonArray? keyLayout = null
        ) =>
            new()
            {
                ["name"] = name,
                ["memberPath"] = new JsonArray(name),
                ["kind"] = kind,
                ["valueTag"] = valueTag,
                ["elementTag"] = elementTag,
                ["keyTag"] = keyTag,
                ["hasInitializer"] = true,
                ["defaultValue"] = null,
                ["referenceContract"] = ReferenceContractJson(StatefulReferenceImplementationType),
                ["elementLayout"] = new JsonArray(),
                ["keyLayout"] = keyLayout ?? new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            };
        referenceType["dynamicFields"] = new JsonArray
        {
            DirectCollection(
                "ByKey",
                3,
                0,
                19,
                20,
                new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Id",
                        ["tag"] = 1,
                        ["referenceContract"] = null,
                    },
                }
            ),
            DirectCollection("Items", 2, 20, 0, 0),
            DirectCollection("Links", 1, 20, 0, 0),
            DirectCollection("Named", 3, 0, 16, 20),
            DirectCollection("Unique", 4, 20, 0, 0),
        };
        return root.ToJsonString();
    }
}
