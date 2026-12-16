using System.Text.Json;
using Acacia.Shared;
using Acacia.Weaver.ShippedMetadata;
using Mono.Cecil;
using Mono.Cecil.Cil;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    private static string StageAggregateCompilerFixture(string manifestJson)
    {
        manifestJson = WithStrictSchema(manifestJson);
        string dll = StageFixture();
        string pdb = Path.ChangeExtension(dll, ".pdb");
        File.Delete(pdb);
        using var assembly = AssemblyDefinition.ReadAssembly(
            dll,
            new ReaderParameters { InMemory = true, AssemblyResolver = new DefaultAssemblyResolver() }
        );
        ModuleDefinition module = assembly.MainModule;
        var manifest = new TypeDefinition(
            "Acacia.Generated",
            "EcsFieldManifest",
            TypeAttributes.Public | TypeAttributes.Abstract | TypeAttributes.Sealed,
            module.TypeSystem.Object
        );
        manifest.Fields.Add(
            new FieldDefinition(
                "Json",
                FieldAttributes.Public | FieldAttributes.Static | FieldAttributes.Literal | FieldAttributes.HasDefault,
                module.TypeSystem.String
            )
            {
                Constant = manifestJson,
            }
        );
        module.Types.Add(manifest);
        CanonicalAssemblyMetadata? shippedCanonical;
        try
        {
            shippedCanonical = ShippedMetadataCanonicalizer.Parse(manifestJson, assembly.Name.FullName);
        }
        catch (WeaverException)
        {
            shippedCanonical = null;
        }
        AddShippedManifestLiteral(
            module,
            "Acacia.Generated",
            "BehaviorTaskManifest",
            "Json",
            $"{{\"schemaVersion\":{ShippedMetadataCompiler.BehaviorTaskManifestSchemaVersion},"
                + "\"tasks\":[],\"leaves\":[]}"
        );
        AddShippedManifestLiteral(
            module,
            "Acacia.Generated",
            "ZoneSchemaManifest",
            "Json",
            "{\"schemaVersion\":" + ManifestSchema + ",\"schemas\":[]}"
        );
        AddShippedManifestLiteral(
            module,
            "Acacia.Generated",
            "BehaviorManifest",
            "Json",
            JsonSerializer.Serialize(
                new
                {
                    schemaVersion = ManifestSchema,
                    behaviors = (shippedCanonical?.ScriptTypes ?? []).Select(type => new
                    {
                        fullName = type.FullName,
                        name = type.FullName[(type.FullName.LastIndexOf('.') + 1)..],
                        typeId = type.TypeId,
                        callbackMask = 0,
                        dimension = "general",
                    }),
                }
            )
        );
        AddShippedManifestLiteral(
            module,
            "Acacia.Generated",
            "DataAssetManifest",
            "Json",
            "{\"schemaVersion\":" + ManifestSchema + ",\"types\":[]}"
        );
        AddShippedManifestLiteral(
            module,
            "Acacia.Engine",
            "GeneratedDescriptorManifest",
            "DescriptorManifestJsonLiteral",
            JsonSerializer.Serialize(
                new
                {
                    schemaVersion = ManifestSchema,
                    components = (shippedCanonical?.ScriptTypes ?? []).Select(type =>
                    {
                        string key = "script://GameAssembly/" + type.FullName;
                        string name = type.FullName[(type.FullName.LastIndexOf('.') + 1)..];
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
                            fields = type
                                .FixedFields.Select(field => Root(field.Name))
                                .Concat(type.DynamicFields.Select(field => Root(field.Name)))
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
            )
        );
        WriteFixtureAssembly(assembly, dll);
        return dll;

        static string Root(string name)
        {
            int separator = name.IndexOf('.');
            return separator < 0 ? name : name[..separator];
        }
    }

    private static void AddForeignAggregateIdentity(string dll, bool addSerializeField, bool addAssetRef)
    {
        var resolver = new DefaultAssemblyResolver();
        resolver.AddSearchDirectory(Path.GetDirectoryName(dll)!);
        resolver.AddSearchDirectory(AppContext.BaseDirectory);
        using var assembly = AssemblyDefinition.ReadAssembly(
            dll,
            new ReaderParameters { InMemory = true, AssemblyResolver = resolver }
        );
        ModuleDefinition module = assembly.MainModule;
        TypeDefinition aggregateRoot = module.GetType("Acacia.Weaver.TestFixtures.AggregateRoot");

        if (addSerializeField)
        {
            var attributeType = new TypeDefinition(
                "Acacia.Engine",
                "SerializeFieldAttribute",
                TypeAttributes.Public | TypeAttributes.Sealed,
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
            MethodReference baseConstructor = module.ImportReference(
                typeof(Attribute).GetConstructor(
                    System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic,
                    binder: null,
                    Type.EmptyTypes,
                    modifiers: null
                )
            );
            ILProcessor il = constructor.Body.GetILProcessor();
            il.Emit(OpCodes.Ldarg_0);
            il.Emit(OpCodes.Call, baseConstructor);
            il.Emit(OpCodes.Ret);
            attributeType.Methods.Add(constructor);
            module.Types.Add(attributeType);

            var field = new FieldDefinition("Spoofed", FieldAttributes.Private, module.TypeSystem.Int32);
            field.CustomAttributes.Add(new CustomAttribute(constructor));
            aggregateRoot.Fields.Add(field);
        }

        if (addAssetRef)
        {
            var foreignAssetRef = new TypeDefinition(
                "Acacia.Engine",
                "AssetRef`1",
                TypeAttributes.Public
                    | TypeAttributes.Sealed
                    | TypeAttributes.SequentialLayout
                    | TypeAttributes.BeforeFieldInit,
                module.ImportReference(typeof(ValueType))
            );
            foreignAssetRef.GenericParameters.Add(new GenericParameter("T", foreignAssetRef));
            module.Types.Add(foreignAssetRef);
            var fieldType = new GenericInstanceType(foreignAssetRef);
            AssemblyNameReference engineReference = module.AssemblyReferences.Single(reference =>
                reference.Name == "Acacia.Engine"
            );
            fieldType.GenericArguments.Add(new TypeReference("Acacia.Engine", "NodeAsset", module, engineReference));
            aggregateRoot.Fields.Add(new FieldDefinition("SpoofAsset", FieldAttributes.Public, fieldType));
        }

        WriteFixtureAssembly(assembly, dll);
    }

    private static void AddShippedManifestLiteral(
        ModuleDefinition module,
        string typeNamespace,
        string typeName,
        string fieldName,
        string value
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
        module.Types.Add(type);
    }

    private static string AggregateCollectionManifest(string flaw = "")
    {
        string valueLayout = flaw switch
        {
            "missing" => "[]",
            "path" => "[{\"path\":\"Missing\",\"tag\":1}]",
            "tag" => "[{\"path\":\"Count\",\"tag\":0}]",
            _ => "[{\"path\":\"Count\",\"tag\":1},"
                + "{\"path\":\"Name\",\"tag\":13},"
                + "{\"path\":\"Point\",\"tag\":8}]",
        };
        string keyLayout = "[{\"path\":\"Code\",\"tag\":1}," + "{\"path\":\"_weight\",\"tag\":0}]";
        return "{\"schemaVersion\":"
            + EcsManifestSchema
            + ",\"types\":[{"
            + "\"fullName\":\""
            + AggregateCollectionScriptFqn
            + "\","
            + "\"typeId\":1,"
            + "\"fixedFields\":[],\"dynamicFields\":["
            + "{\"name\":\"Values\",\"memberPath\":[\"Values\"],\"kind\":1,"
            + "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":"
            + valueLayout
            + ",\"keyLayout\":[],\"valueLayout\":[]},"
            + "{\"name\":\"Items\",\"memberPath\":[\"Items\"],\"kind\":2,"
            + "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":"
            + valueLayout
            + ",\"keyLayout\":[],\"valueLayout\":[]},"
            + "{\"name\":\"ByKey\",\"memberPath\":[\"ByKey\"],\"kind\":3,"
            + "\"elementTag\":0,\"keyTag\":19,\"valueTag\":1,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":[],\"keyLayout\":"
            + keyLayout
            + ",\"valueLayout\":[]},"
            + "{\"name\":\"ByValue\",\"memberPath\":[\"ByValue\"],\"kind\":3,"
            + "\"elementTag\":0,\"keyTag\":1,\"valueTag\":19,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":"
            + valueLayout
            + "},"
            + "{\"name\":\"NodesByKey\",\"memberPath\":[\"NodesByKey\"],\"kind\":3,"
            + "\"elementTag\":0,\"keyTag\":19,\"valueTag\":18,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":[],\"keyLayout\":"
            + keyLayout
            + ",\"valueLayout\":[]},"
            + "{\"name\":\"NodesById\",\"memberPath\":[\"NodesById\"],\"kind\":3,"
            + "\"elementTag\":0,\"keyTag\":1,\"valueTag\":18,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]},"
            + "{\"name\":\"Keys\",\"memberPath\":[\"Keys\"],\"kind\":4,"
            + "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":[],"
            + "\"elementLayout\":"
            + keyLayout
            + ",\"keyLayout\":[],\"valueLayout\":[]}],"
            + "\"aggregateFields\":[]}]}";
    }

    private static string AggregateIntermediateCollectionManifest() =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + AggregateIntermediateCollectionScriptFqn
        + "\","
        + "\"typeId\":1,"
        + "\"fixedFields\":[],\"dynamicFields\":[{"
        + "\"name\":\"Values\",\"memberPath\":[\"Values\"],\"kind\":2,"
        + "\"elementTag\":19,\"keyTag\":0,\"valueTag\":0,"
        + "\"hasInitializer\":true,\"defaultValue\":[],"
        + "\"elementLayout\":[{\"path\":\"Nested.Value\",\"tag\":1}],"
        + "\"keyLayout\":[],\"valueLayout\":[]}],\"aggregateFields\":[]}]}";

    private static string AggregateNestedGenericManifest(string diagnosticTypeName) =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + AggregateNestedGenericScriptFqn
        + "\","
        + "\"typeId\":1,"
        + "\"fixedFields\":[{\"name\":\"Settings._outer\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Settings\",\"_outer\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
        + "\"dynamicFields\":[{\"name\":\"Settings._inner\","
        + "\"memberPath\":[\"Settings\",\"_inner\"],\"kind\":0,"
        + "\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,"
        + "\"hasInitializer\":true,\"defaultValue\":null,"
        + "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]}],"
        + "\"aggregateFields\":[{\"name\":\"Settings\","
        + "\"memberPath\":[\"Settings\"],\"typeName\":\""
        + diagnosticTypeName
        + "\","
        + "\"isValueType\":false}]}]}";

    private static string AggregateCtorManifest() =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + AggregateCtorScriptFqn
        + "\",\"typeId\":1,"
        + "\"fixedFields\":["
        + "{\"name\":\"Top.Value\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Top\",\"Value\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
        + "{\"name\":\"Root.Nested.Value\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Root\",\"Nested\",\"Value\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
        + "\"dynamicFields\":[{\"name\":\"Items\",\"memberPath\":[\"Items\"],"
        + "\"kind\":2,\"elementTag\":19,\"keyTag\":0,\"valueTag\":0,"
        + "\"hasInitializer\":true,\"defaultValue\":[],"
        + "\"elementLayout\":[{\"path\":\"Value\",\"tag\":1}],"
        + "\"keyLayout\":[],\"valueLayout\":[]}],"
        + "\"aggregateFields\":["
        + "{\"name\":\"Top\",\"memberPath\":[\"Top\"],"
        + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorState\","
        + "\"isValueType\":true},"
        + "{\"name\":\"Root\",\"memberPath\":[\"Root\"],"
        + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorContainer\","
        + "\"isValueType\":false},"
        + "{\"name\":\"Root.Nested\",\"memberPath\":[\"Root\",\"Nested\"],"
        + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateCtorState\","
        + "\"isValueType\":true}]}]}";

    private static string AggregateSharedRootManifest(bool incompatible)
    {
        string first = AggregateSharedRootTypeManifest(AggregateSharedRootScriptAFqn, includePadding: false, typeId: 1);
        string second = AggregateSharedRootTypeManifest(
            AggregateSharedRootScriptBFqn,
            includePadding: incompatible,
            typeId: 2
        );
        return "{\"schemaVersion\":" + EcsManifestSchema + ",\"types\":[" + first + "," + second + "]}";
    }

    private static string AggregateSharedRootTypeManifest(string fullName, bool includePadding, ulong typeId)
    {
        string padding = includePadding
            ? "{\"name\":\"Padding\",\"rustType\":\"test\","
                + "\"memberPath\":[\"Padding\"],\"size\":4,\"align\":4,"
                + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            : string.Empty;
        return "{\"fullName\":\""
            + fullName
            + "\",\"typeId\":"
            + typeId
            + ","
            + "\"fixedFields\":["
            + padding
            + "{\"name\":\"Settings.Value\",\"rustType\":\"test\","
            + "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4,"
            + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
            + "\"dynamicFields\":[],\"aggregateFields\":[{"
            + "\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateSharedState\","
            + "\"isValueType\":false}]}";
    }

    private static string AggregateHiddenManifest(
        string fullName = AggregateHiddenScriptFqn,
        string aggregateTypeName = "Acacia.Weaver.TestFixtures.AggregateHiddenDerived"
    ) =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + fullName
        + "\",\"typeId\":1,"
        + "\"fixedFields\":[{\"name\":\"Settings.Value\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
        + "\"dynamicFields\":[],\"aggregateFields\":[{"
        + "\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
        + "\"typeName\":\""
        + aggregateTypeName
        + "\","
        + "\"isValueType\":false}]}]}";

    private static string MalformedManifest(string flaw)
    {
        string aggregateCollection = AggregateCollectionManifest();
        return flaw switch
        {
            "root_extra" => aggregateCollection.Replace(
                "{\"schemaVersion\":" + EcsManifestSchema + ",",
                "{\"schemaVersion\":" + EcsManifestSchema + ",\"extra\":0,",
                StringComparison.Ordinal
            ),
            "byte_overflow" => aggregateCollection.Replace(
                "\"elementTag\":19",
                "\"elementTag\":256",
                StringComparison.Ordinal
            ),
            "dot_member" => AggregateRootManifest()
                .Replace(
                    "\"memberPath\":[\"Settings\",\"Nested\",\"Number\"]",
                    "\"memberPath\":[\"Settings\",\"Nested.Number\"]",
                    StringComparison.Ordinal
                ),
            "duplicate_layout" => aggregateCollection.Replace(
                "{\"path\":\"_weight\",\"tag\":0}",
                "{\"path\":\"Code\",\"tag\":0}",
                StringComparison.Ordinal
            ),
            "prefix_layout" => aggregateCollection.Replace(
                "{\"path\":\"_weight\",\"tag\":0}",
                "{\"path\":\"Code.Child\",\"tag\":0}",
                StringComparison.Ordinal
            ),
            "nonaggregate_layout" => aggregateCollection.Replace(
                "\"elementTag\":19",
                "\"elementTag\":1",
                StringComparison.Ordinal
            ),
            "aggregate_empty" => AggregateCollectionManifest("missing"),
            "reference_key" => aggregateCollection.Replace("\"keyTag\":19", "\"keyTag\":17", StringComparison.Ordinal),
            "aggregate_scalar" => AggregateRootManifest()
                .Replace(
                    "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
                    "\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":19",
                    StringComparison.Ordinal
                ),
            _ => throw new InvalidOperationException(flaw),
        };
    }

    private static string AggregateRootManifest(string fullName = AggregateRootScriptFqn)
    {
        const string emptyLayouts = "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]";
        return "{\"schemaVersion\":"
            + EcsManifestSchema
            + ",\"types\":[{"
            + "\"fullName\":\""
            + fullName
            + "\","
            + "\"typeId\":1,"
            + "\"fixedFields\":["
            + "{\"name\":\"Settings._secret\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"_secret\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            + "{\"name\":\"Settings.Nested._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\""
            + "_value\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            + "{\"name\":\"Settings.Nested.Number\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\""
            + "Number\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            + "{\"name\":\"Settings.Box._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Box\",\"_value\""
            + "],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
            + "{\"name\":\"Settings.StructBox.Value\","
            + "\"rustType\":\"test\","
            + "\"memberPath\":[\"Settings\",\"StructBox\",\"Value\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
            + "\"dynamicFields\":["
            + "{\"name\":\"Settings.Samples\",\"memberPath\":[\"Settings\",\"Samples\"],"
            + "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":null,"
            + emptyLayouts
            + "},"
            + "{\"name\":\"Settings.Labels\",\"memberPath\":[\"Settings\",\"Labels\"],"
            + "\"kind\":2,\"elementTag\":13,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":null,"
            + emptyLayouts
            + "},"
            + "{\"name\":\"Settings.Names\",\"memberPath\":[\"Settings\",\"Names\"],"
            + "\"kind\":3,\"elementTag\":0,\"keyTag\":1,\"valueTag\":13,"
            + "\"hasInitializer\":true,\"defaultValue\":null,"
            + emptyLayouts
            + "},"
            + "{\"name\":\"Settings.Seen\",\"memberPath\":[\"Settings\",\"Seen\"],"
            + "\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":true,\"defaultValue\":null,"
            + emptyLayouts
            + "}],"
            + "\"aggregateFields\":["
            + "{\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateRoot\",\"isValueType\":false},"
            + "{\"name\":\"Settings.Nested\",\"memberPath\":[\"Settings\",\"Nested\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\",\"isValueType\":true},"
            + "{\"name\":\"Settings.Box\",\"memberPath\":[\"Settings\",\"Box\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateBox<System.Int32>\",\"isValueType\":false},"
            + "{\"name\":\"Settings.StructBox\",\"memberPath\":[\"Settings\",\"StructBox\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateStructBox<System.Int32>\","
            + "\"isValueType\":true}]}]}";
    }

    private static string AggregateStructRootManifest()
    {
        const string emptyLayouts = "\"elementLayout\":[],\"keyLayout\":[],\"valueLayout\":[]";
        return "{\"schemaVersion\":"
            + EcsManifestSchema
            + ",\"types\":[{"
            + "\"fullName\":\""
            + AggregateStructRootScriptFqn
            + "\","
            + "\"typeId\":1,"
            + "\"fixedFields\":["
            + "{\"name\":\"Settings._secret\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"_secret\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0},"
            + "{\"name\":\"Settings.Nested._value\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\""
            + "_value\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0},"
            + "{\"name\":\"Settings.Nested.Number\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Nested\",\""
            + "Number\"],"
            + "\"size\":4,\"align\":4,\"typeTag\":1,\"hasInitializer\":false,\"defaultValue\":0}],"
            + "\"dynamicFields\":[{"
            + "\"name\":\"Settings.Samples\",\"memberPath\":[\"Settings\",\"Samples\"],"
            + "\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,"
            + "\"hasInitializer\":false,\"defaultValue\":null,"
            + emptyLayouts
            + "}],"
            + "\"aggregateFields\":["
            + "{\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateStructRoot\",\"isValueType\":true},"
            + "{\"name\":\"Settings.Nested\",\"memberPath\":[\"Settings\",\"Nested\"],"
            + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateNestedValue\","
            + "\"isValueType\":true}]}]}";
    }

    private static string PrivateCtorAggregateRootManifest() =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + PrivateCtorAggregateRootScriptFqn
        + "\","
        + "\"typeId\":1,"
        + "\"fixedFields\":[{\"name\":\"Settings.Value\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Settings\",\"Value\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0}],"
        + "\"dynamicFields\":[],\"aggregateFields\":[{"
        + "\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
        + "\"typeName\":\"Acacia.Weaver.TestFixtures.PrivateCtorAggregateRoot\","
        + "\"isValueType\":false}]}]}";

    private static string AggregateInheritedRootManifest() =>
        "{\"schemaVersion\":"
        + EcsManifestSchema
        + ",\"types\":[{"
        + "\"fullName\":\""
        + AggregateInheritedRootScriptFqn
        + "\","
        + "\"typeId\":1,"
        + "\"fixedFields\":["
        + "{\"name\":\"Settings._baseValue\",\"rustType\":\"test\","
        + "\"memberPath\":[\"Settings\",\"_baseValue\"],\"size\":4,\"align\":4,"
        + "\"typeTag\":1,\"hasInitializer\":true,\"defaultValue\":0},"
        + "{\"name\":\"Settings.Own\",\"rustType\":\"test\",\"memberPath\":[\"Settings\",\"Own\"],"
        + "\"size\":4,\"align\":4,\"typeTag\":1,"
        + "\"hasInitializer\":true,\"defaultValue\":0}],"
        + "\"dynamicFields\":[],\"aggregateFields\":[{"
        + "\"name\":\"Settings\",\"memberPath\":[\"Settings\"],"
        + "\"typeName\":\"Acacia.Weaver.TestFixtures.AggregateDerived\","
        + "\"isValueType\":false}]}]}";

    private static List<string> NonEmptyLines(string path) =>
        File.ReadAllLines(path).Where(l => l.Trim().Length > 0).ToList();

    private static int CountCalls(IEnumerable<Instruction> body, string methodName) =>
        body.Count(i =>
            (i.OpCode == OpCodes.Call || i.OpCode == OpCodes.Callvirt)
            && i.Operand is MethodReference reference
            && reference.Name == methodName
        );

    private static int CountCallsContaining(IEnumerable<Instruction> body, string methodNamePart) =>
        body.Count(i =>
            (i.OpCode == OpCodes.Call || i.OpCode == OpCodes.Callvirt)
            && i.Operand is MethodReference reference
            && reference.Name.Contains(methodNamePart, StringComparison.Ordinal)
        );

    private static bool IsAggregateCtorStateNewobj(Instruction instruction) =>
        instruction.OpCode == OpCodes.Newobj
        && instruction.Operand is MethodReference constructor
        && constructor.DeclaringType.FullName.EndsWith("AggregateCtorState", StringComparison.Ordinal)
        && constructor.Parameters.Count == 0;

    private static bool HasLdcI8(IEnumerable<Instruction> body, long value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I8 && i.Operand is long operand && operand == value);

    private static void AssertFirstFieldIdArgument(MethodDefinition method, string calledMethod, int expectedFieldId)
    {
        Instruction call = method.Body.Instructions.Single(instruction =>
            instruction.OpCode.Code is Code.Call or Code.Callvirt
            && instruction.Operand is MethodReference reference
            && reference.Name == calledMethod
        );
        Instruction fieldId = method
            .Body.Instructions.Take(method.Body.Instructions.IndexOf(call))
            .First(instruction => instruction.OpCode == OpCodes.Ldc_I4);
        Assert.Equal(expectedFieldId, Assert.IsType<int>(fieldId.Operand));
    }

    private static void AssertFieldIdArgument(MethodDefinition method, string calledMethod, int expectedFieldId)
    {
        Instruction call = method.Body.Instructions.Single(instruction =>
            instruction.OpCode.Code is Code.Call or Code.Callvirt
            && instruction.Operand is MethodReference reference
            && reference.Name == calledMethod
        );
        int callIndex = method.Body.Instructions.IndexOf(call);
        Assert.True(callIndex >= 3);
        Assert.Equal(OpCodes.Ldarg_0, method.Body.Instructions[callIndex - 3].OpCode);
        Assert.Equal(OpCodes.Ldc_I4, method.Body.Instructions[callIndex - 2].OpCode);
        Assert.Equal(expectedFieldId, Assert.IsType<int>(method.Body.Instructions[callIndex - 2].Operand));
        Assert.Equal(OpCodes.Ldstr, method.Body.Instructions[callIndex - 1].OpCode);
    }

    private static bool HasLdcI4(IEnumerable<Instruction> body, int value) =>
        body.Any(i => i.OpCode == OpCodes.Ldc_I4 && i.Operand is int operand && operand == value);
}
