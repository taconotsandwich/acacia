using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    private static void AddManifestLiterals(
        ModuleDefinition module,
        string assemblyName,
        CanonicalAssemblyMetadata canonical,
        string? behaviorManifest,
        string? dataManifest,
        string? descriptorManifest,
        string? behaviorTaskManifest,
        bool poisonInitializers
    )
    {
        string dataFullName = assemblyName + ".Data";
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes(dataFullName));
        string defaultBehavior = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                behaviors = canonical.ScriptTypes.Select(script => new
                {
                    fullName = script.FullName,
                    name = script.FullName[(script.FullName.LastIndexOf('.') + 1)..],
                    typeId = script.TypeId,
                    callbackMask = 0,
                    dimension = "general",
                }),
            }
        );
        string defaultDescriptor = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                components = canonical.ScriptTypes.Select(script =>
                {
                    string key = "script://GameAssembly/" + script.FullName;
                    string name = script.FullName[(script.FullName.LastIndexOf('.') + 1)..];
                    return new
                    {
                        id = DescriptorIdContract.DescriptorId(key),
                        key,
                        name,
                        displayName = name,
                        category = "scripting",
                        dimension = "any",
                        classification = new
                        {
                            authoring = true,
                            runtimeOnly = false,
                            hidden = false,
                            serializable = true,
                            scriptVisible = true,
                        },
                        required = Array.Empty<object>(),
                        fields = script
                            .FixedFields.Select(field => FieldRoot(field.Name))
                            .Concat(script.DynamicFields.Select(field => FieldRoot(field.Name)))
                            .Distinct(StringComparer.Ordinal)
                            .Select(fieldName => new
                            {
                                name = fieldName,
                                displayName = fieldName,
                                ty = new { kind = "string" },
                                attributes = Array.Empty<object>(),
                                visibility = new
                                {
                                    serializable = true,
                                    editorVisible = true,
                                    scriptVisible = true,
                                },
                            }),
                    };
                }),
            }
        );
        AddLiteralType(
            module,
            "Acacia.Generated",
            "BehaviorManifest",
            "Json",
            behaviorManifest ?? defaultBehavior,
            poisonInitializers
        );
        AddLiteralType(
            module,
            "Acacia.Generated",
            "DataAssetManifest",
            "Json",
            dataManifest
                ?? $"{{\"schemaVersion\":{ManifestSchema},\"types\":[{{\"fullName\":\"{dataFullName}\",\"name\":\""
                    + $"Data\",\"typeId\":{typeId},\"fields\":[]}}]}}",
            poisonInitializers
        );
        AddLiteralType(
            module,
            "Acacia.Engine",
            "GeneratedDescriptorManifest",
            "DescriptorManifestJsonLiteral",
            descriptorManifest ?? defaultDescriptor,
            poisonInitializers
        );
        AddLiteralType(
            module,
            "Acacia.Generated",
            "BehaviorTaskManifest",
            "Json",
            behaviorTaskManifest ?? EmptyBehaviorTaskManifest,
            poisonInitializers
        );
        AddLiteralType(
            module,
            "Acacia.Generated",
            "ZoneSchemaManifest",
            "Json",
            EmptyZoneSchemaManifest,
            poisonInitializers
        );

        static string FieldRoot(string name)
        {
            int separator = name.IndexOf('.');
            return separator < 0 ? name : name[..separator];
        }
    }

    private static void AddLiteralType(
        ModuleDefinition module,
        string typeNamespace,
        string typeName,
        string fieldName,
        string value,
        bool poisonInitializer
    )
    {
        var type = new TypeDefinition(
            typeNamespace,
            typeName,
            TypeAttributes.Class | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        type.Fields.Add(
            new FieldDefinition(
                fieldName,
                FieldAttributes.Assembly
                    | FieldAttributes.Static
                    | FieldAttributes.Literal
                    | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant = value,
            }
        );
        if (poisonInitializer)
        {
            var initializer = new MethodDefinition(
                ".cctor",
                MethodAttributes.Private
                    | MethodAttributes.Static
                    | MethodAttributes.SpecialName
                    | MethodAttributes.RTSpecialName,
                module.TypeSystem.Void
            );
            ILProcessor il = initializer.Body.GetILProcessor();
            il.Emit(OpCodes.Ldnull);
            il.Emit(OpCodes.Throw);
            type.Methods.Add(initializer);
        }
        module.Types.Add(type);
    }

    private static MethodDefinition AddAttributeType(
        ModuleDefinition module,
        string name,
        IReadOnlyList<TypeReference> parameterTypes
    )
    {
        var attribute = new TypeDefinition(
            "Acacia.Engine.CompilerServices",
            name,
            TypeAttributes.Class | TypeAttributes.Sealed,
            module.ImportReference(typeof(Attribute))
        );
        var constructor = new MethodDefinition(
            ".ctor",
            MethodAttributes.Public
                | MethodAttributes.HideBySig
                | MethodAttributes.SpecialName
                | MethodAttributes.RTSpecialName,
            module.TypeSystem.Void
        );
        for (int index = 0; index < parameterTypes.Count; index++)
            constructor.Parameters.Add(
                new ParameterDefinition($"value{index}", ParameterAttributes.None, parameterTypes[index])
            );
        constructor.Body.GetILProcessor().Emit(OpCodes.Ret);
        attribute.Methods.Add(constructor);
        module.Types.Add(attribute);
        return constructor;
    }

    private static string ScriptManifest(string fullName, ulong typeId)
    {
        return new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray
            {
                TypeJson(fullName, typeId, false, new JsonArray { FixedFieldJson("Count", 1, "i32", 4, 4, null) }),
            },
        }.ToJsonString();
    }

    private static string ReferenceManifest(string scriptFullName, ulong scriptTypeId, string referenceFullName)
    {
        ulong referenceTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes(referenceFullName));
        JsonObject contract = ContractJson(referenceFullName, referenceTypeId);
        return new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray { TypeJson(referenceFullName, referenceTypeId, true, new JsonArray()) },
            ["types"] = new JsonArray
            {
                TypeJson(
                    scriptFullName,
                    scriptTypeId,
                    false,
                    new JsonArray { FixedFieldJson("Payload", 20, "u64", 8, 8, contract) }
                ),
            },
        }.ToJsonString();
    }

    private static string ReplicatedReferenceManifest(
        string scriptFullName,
        ulong scriptTypeId,
        string referenceFullName
    )
    {
        JsonObject manifest = JsonNode
            .Parse(ReferenceManifest(scriptFullName, scriptTypeId, referenceFullName))!
            .AsObject();
        manifest["types"]![0]!["fixedFields"]![0]!["replicated"] = true;
        return manifest.ToJsonString();
    }

    private static string AggregateManifest(string fullName, ulong typeId)
    {
        JsonObject type = TypeJson(fullName, typeId, false, new JsonArray());
        type["dynamicFields"] = new JsonArray
        {
            new JsonObject
            {
                ["name"] = "Values",
                ["kind"] = 1,
                ["elementTag"] = 19,
                ["keyTag"] = 0,
                ["valueTag"] = 0,
                ["replicated"] = false,
                ["predict"] = false,
                ["interpolate"] = false,
                ["hasInitializer"] = false,
                ["defaultValue"] = new JsonArray(),
                ["memberPath"] = new JsonArray("Values"),
                ["referenceContract"] = null,
                ["elementLayout"] = new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Nested.Value",
                        ["tag"] = 1,
                        ["referenceContract"] = null,
                    },
                },
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            },
        };
        return new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray { type },
        }.ToJsonString();
    }

    private static JsonObject TypeJson(string fullName, ulong typeId, bool isReference, JsonArray fixedFields)
    {
        var type = new JsonObject
        {
            ["fullName"] = fullName,
            ["typeId"] = CanonicalTypeId(fullName),
            ["fixedFields"] = fixedFields,
            ["dynamicFields"] = new JsonArray(),
            ["aggregateFields"] = new JsonArray(),
        };
        if (isReference)
            type["factoryEligible"] = true;
        return type;
    }

    private static JsonObject FixedFieldJson(
        string name,
        int tag,
        string rustType,
        int size,
        int align,
        JsonObject? contract
    )
    {
        return new JsonObject
        {
            ["name"] = name,
            ["rustType"] = rustType,
            ["size"] = size,
            ["align"] = align,
            ["typeTag"] = tag,
            ["replicated"] = false,
            ["predict"] = false,
            ["interpolate"] = false,
            ["hasInitializer"] = false,
            ["defaultValue"] = null,
            ["memberPath"] = new JsonArray(name),
            ["referenceContract"] = contract,
        };
    }

    private static JsonObject ContractJson(string fullName, ulong typeId)
    {
        return new JsonObject
        {
            ["declaredType"] = "Contracts.IPayload",
            ["implementers"] = new JsonArray
            {
                new JsonObject { ["fullName"] = fullName, ["typeId"] = typeId },
            },
        };
    }

    private static string ReadString(BinaryReader reader)
    {
        ushort length = reader.ReadUInt16();
        return Encoding.UTF8.GetString(reader.ReadBytes(length));
    }

    private static ulong CanonicalTypeId(string fullName) => XxHash64.Hash(Encoding.UTF8.GetBytes(fullName));

    private static JsonObject ValidDescriptorManifest(string fullName)
    {
        string key = "script://GameAssembly/" + fullName;
        string name = fullName[(fullName.LastIndexOf('.') + 1)..];
        return new JsonObject
        {
            ["schemaVersion"] = ManifestSchema,
            ["components"] = new JsonArray
            {
                new JsonObject
                {
                    ["id"] = DescriptorIdContract.DescriptorId(key),
                    ["key"] = key,
                    ["name"] = name,
                    ["displayName"] = name,
                    ["category"] = "scripting",
                    ["dimension"] = "any",
                    ["classification"] = new JsonObject
                    {
                        ["authoring"] = true,
                        ["runtimeOnly"] = false,
                        ["hidden"] = false,
                        ["serializable"] = true,
                        ["scriptVisible"] = true,
                    },
                    ["required"] = new JsonArray(),
                    ["fields"] = new JsonArray
                    {
                        new JsonObject
                        {
                            ["name"] = "Count",
                            ["displayName"] = "Count",
                            ["ty"] = new JsonObject { ["kind"] = "i32" },
                            ["attributes"] = new JsonArray(),
                            ["visibility"] = new JsonObject
                            {
                                ["serializable"] = true,
                                ["editorVisible"] = true,
                                ["scriptVisible"] = true,
                            },
                        },
                    },
                },
            },
        };
    }

    private static readonly string EmptyBehaviorManifest =
        "{\"schemaVersion\":" + ManifestSchema + ",\"behaviors\":[]}";
    private static readonly string EmptyDataManifest = "{\"schemaVersion\":" + ManifestSchema + ",\"types\":[]}";
    private static readonly string EmptyDescriptorManifest =
        "{\"schemaVersion\":" + ManifestSchema + ",\"components\":[]}";
    private static readonly string EmptyBehaviorTaskManifest = TaskManifest();
    private static readonly string EmptyZoneSchemaManifest =
        "{\"schemaVersion\":" + ManifestSchema + ",\"schemas\":[]}";
}
