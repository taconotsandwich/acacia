using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Weaver.ShippedMetadata;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCanonicalizer;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    [Fact]
    public void Network_schema_matches_rust_for_dynamic_aggregate_reference_contract()
    {
        const string referenceName = "Metadata.Payload";
        ulong referenceTypeId = CanonicalTypeId(referenceName);
        JsonObject contract = ContractJson(referenceName, referenceTypeId);
        JsonObject script = TypeJson("Metadata.NetworkContract", 1, false, new JsonArray());
        script["dynamicFields"] = new JsonArray
        {
            new JsonObject
            {
                ["name"] = "Values",
                ["kind"] = 1,
                ["elementTag"] = 19,
                ["keyTag"] = 0,
                ["valueTag"] = 0,
                ["replicated"] = true,
                ["predict"] = true,
                ["interpolate"] = false,
                ["hasInitializer"] = false,
                ["defaultValue"] = null,
                ["memberPath"] = new JsonArray("Values"),
                ["referenceContract"] = null,
                ["elementLayout"] = new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Nested.Count",
                        ["tag"] = 1,
                        ["referenceContract"] = null,
                    },
                    new JsonObject
                    {
                        ["path"] = "Nested.Payload",
                        ["tag"] = 20,
                        ["referenceContract"] = contract,
                    },
                },
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            },
        };
        string manifest = new JsonObject
        {
            ["schemaVersion"] = EcsManifestSchema,
            ["referenceTypes"] = new JsonArray { TypeJson(referenceName, referenceTypeId, true, new JsonArray()) },
            ["types"] = new JsonArray { script },
        }.ToJsonString();

        CanonicalTypeMetadata type = Assert.Single(
            ShippedMetadataCanonicalizer.Parse(manifest, "Metadata.NetworkContract").ScriptTypes
        );
        Assert.Equal(0x2691ABE5695189BEUL, type.NetworkSchemaId);
    }

    [Fact]
    public void Metadata_requires_explicit_replication_policy_fields()
    {
        JsonObject manifest = JsonNode.Parse(ScriptManifest("Metadata.Policy", 1))!.AsObject();
        manifest["types"]![0]!["fixedFields"]![0]!.AsObject().Remove("replicated");

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCanonicalizer.Parse(manifest.ToJsonString(), "Metadata.Policy")
        );
        Assert.Contains("replicated", error.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Metadata_rejects_noncanonical_fixed_field_tag_shapes()
    {
        AssertRejected(1, "u8", 4, 4, "requires rustType 'i32'");
        AssertRejected(1, "i32", 8, 4, "size 4");
        AssertRejected(16, "string", 8, 8, "unsupported type tag 16");
        AssertRejected(20, "u32", 4, 4, "requires rustType 'u64'");

        static void AssertRejected(int tag, string rustType, int size, int align, string expected)
        {
            JsonObject manifest = JsonNode.Parse(ScriptManifest($"FixedShape.Tag{tag}_{size}_{align}", 1))!.AsObject();
            JsonObject field = manifest["types"]![0]!["fixedFields"]![0]!.AsObject();
            field["typeTag"] = tag;
            field["rustType"] = rustType;
            field["size"] = size;
            field["align"] = align;

            WeaverException error = Assert.Throws<WeaverException>(() =>
                CreateAssembly($"FixedShape_{tag}_{size}_{align}", manifest.ToJsonString())
            );
            Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void Metadata_rejects_malformed_dynamic_role_shapes()
    {
        AssertRejected("UnusedKey", field => field["keyTag"] = 1, "unused key tag");
        AssertRejected(
            "UnsupportedTag",
            field =>
            {
                field["elementTag"] = 21;
                field["elementLayout"] = new JsonArray();
            },
            "unsupported tag 21"
        );
        AssertRejected(
            "EmptyAggregate",
            field => field["elementLayout"] = new JsonArray(),
            "requires a nonempty layout"
        );
        AssertRejected("NonAggregateLayout", field => field["elementTag"] = 1, "requires an empty layout");
        AssertRejected(
            "DictionaryKey",
            field =>
            {
                field["kind"] = 3;
                field["elementTag"] = 0;
                field["elementLayout"] = new JsonArray();
                field["keyTag"] = 17;
                field["keyLayout"] = new JsonArray();
                field["valueTag"] = 1;
                field["valueLayout"] = new JsonArray();
            },
            "unsupported dictionary key tag 17"
        );
        AssertRejected(
            "ScalarRid",
            field =>
            {
                field["kind"] = 0;
                field["elementTag"] = 0;
                field["elementLayout"] = new JsonArray();
                field["keyTag"] = 0;
                field["keyLayout"] = new JsonArray();
                field["valueTag"] = 20;
                field["valueLayout"] = new JsonArray();
            },
            "cannot use a direct reference RID scalar"
        );

        static void AssertRejected(string suffix, Action<JsonObject> mutate, string expected)
        {
            JsonObject manifest = JsonNode.Parse(AggregateManifest("DynamicShape." + suffix, 1))!.AsObject();
            JsonObject field = manifest["types"]![0]!["dynamicFields"]![0]!.AsObject();
            mutate(field);

            WeaverException error = Assert.Throws<WeaverException>(() =>
                CreateAssembly("DynamicShape_" + suffix, manifest.ToJsonString())
            );
            Assert.Contains(expected, error.Message, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void Script_fields_uses_final_sanitized_collision_keys_and_prefixes_reserved_names()
    {
        const string encodedName = "RustNames.FooU002DBar";
        const string punctuationName = "RustNames.Foo-Bar";
        const string reservedName = "RustNames.type";
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile([
            CreateAssembly("RustEncodedName", ScriptManifest(encodedName, 1)),
            CreateAssembly("RustPunctuationName", ScriptManifest(punctuationName, 1)),
            CreateAssembly("RustReservedName", ScriptManifest(reservedName, 1)),
        ]);

        Assert.Contains(
            $"pub struct FooU002DBar_{CanonicalTypeId(encodedName):x16}Fields",
            artifacts.ScriptFields,
            StringComparison.Ordinal
        );
        Assert.Contains(
            $"pub struct FooU002DBar_{CanonicalTypeId(punctuationName):x16}Fields",
            artifacts.ScriptFields,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain("pub struct FooU002DBarFields", artifacts.ScriptFields, StringComparison.Ordinal);
        Assert.Contains("pub struct Type_typeFields", artifacts.ScriptFields, StringComparison.Ordinal);
    }

    [Fact]
    public void Field_map_v1_rejects_offset_and_string_overflow()
    {
        CanonicalFixedField offsetField = SyntheticFixedField("Value");
        CanonicalTypeMetadata offsetOverflow = new(
            "Limits.OffsetOverflow",
            202,
            [offsetField],
            [],
            [],
            new CanonicalStructLayout(
                ushort.MaxValue + 5,
                1,
                [new CanonicalFieldLayout(ushort.MaxValue + 1, offsetField)]
            ),
            202,
            0,
            [2],
            "1:Value:65536:4:1",
            new Dictionary<string, uint>(StringComparer.Ordinal) { ["Value"] = 1 },
            false
        );
        WeaverException offsetError = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([SyntheticAssembly("Limits.Offset", offsetOverflow)])
        );
        Assert.Contains("offset", offsetError.Message, StringComparison.Ordinal);

        CanonicalFixedField stringField = SyntheticFixedField(new string('x', ushort.MaxValue + 1));
        CanonicalTypeMetadata stringOverflow = new(
            "Limits.StringOverflow",
            203,
            [stringField],
            [],
            [],
            new CanonicalStructLayout(4, 4, [new CanonicalFieldLayout(0, stringField)]),
            203,
            0,
            [3],
            string.Empty,
            new Dictionary<string, uint>(StringComparer.Ordinal) { [stringField.Name] = 1 },
            false
        );
        WeaverException stringError = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([SyntheticAssembly("Limits.String", stringOverflow)])
        );
        Assert.Contains("string limit", stringError.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_rejects_woven_type_identity_disagreement()
    {
        string path = CreateAssembly(
            "WrongTypeIdentity",
            ScriptManifest("Game.WrongTypeIdentityScript", 62),
            typeIdDelta: 1
        );

        WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Extract(path));

        Assert.Contains("type-specific", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_uses_Cecil_literals_without_running_target_initializers()
    {
        string path = CreateAssembly(
            "PoisonedInitializers",
            ScriptManifest("Game.PoisonedInitializerScript", 63),
            poisonManifestInitializers: true
        );

        ShippedAssemblyMetadata metadata = ShippedMetadataCompiler.Extract(path);

        Assert.Single(metadata.TypeFingerprints);
        Assert.Equal(System.Security.Cryptography.SHA256.HashData(File.ReadAllBytes(path)), metadata.ContentHash);
    }

    [Fact]
    public void Merge_rejects_cross_assembly_behavior_identity_conflicts()
    {
        string behavior = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                behaviors = new[]
                {
                    new
                    {
                        fullName = "Shared.Script",
                        name = "Script",
                        typeId = CanonicalTypeId("Shared.Script"),
                        callbackMask = 0,
                        dimension = "general",
                    },
                },
            }
        );
        ShippedAssemblyMetadata first = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "BehaviorConflict.First",
                ScriptManifest("BehaviorConflict.FirstScript", 64),
                behaviorManifest: behavior
            )
        );
        ShippedAssemblyMetadata second = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "BehaviorConflict.Second",
                ScriptManifest("BehaviorConflict.SecondScript", 65),
                behaviorManifest: behavior
            )
        );

        WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([first, second]));

        Assert.Contains("behavior rows do not exactly match", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_accepts_behavior_callback_masks_above_sixteen_bits()
    {
        // The callback mask is 32 bits wide on both sides of the FFI, so the
        // manifest validator has to read it as a uint. A narrower read would
        // reject any row that uses the upper bits as a malformed manifest.
        const string fullName = "WideMask.Script";
        string behavior = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                behaviors = new[]
                {
                    new
                    {
                        fullName,
                        name = "Script",
                        typeId = CanonicalTypeId(fullName),
                        callbackMask = 0x8000_0104u,
                        dimension = "general",
                    },
                },
            }
        );
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
            CreateAssembly("WideMask", ScriptManifest(fullName, 1), behaviorManifest: behavior)
        );

        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([assembly]);

        Assert.NotEmpty(artifacts.FieldMap);
    }

    [Fact]
    public void Merge_rejects_missing_or_unknown_behavior_properties()
    {
        const string fullName = "BehaviorShape.Script";
        string behavior = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                behaviors = new[]
                {
                    new
                    {
                        fullName,
                        name = "Script",
                        typeId = CanonicalTypeId(fullName),
                        callbackMask = 0,
                        unexpected = true,
                    },
                },
            }
        );
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
            CreateAssembly("BehaviorShape", ScriptManifest(fullName, 1), behaviorManifest: behavior)
        );

        WeaverException error = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([assembly]));

        Assert.Contains("missing or unknown properties", error.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("[\"Old.Script\",\"Older.Script\"]", null)]
    [InlineData("[]", "malformed former names")]
    [InlineData("[\"\"]", "malformed former names")]
    [InlineData("\"Old.Script\"", "malformed former names")]
    public void Merge_carries_a_behavior_s_former_names_and_rejects_malformed_ones(string formerNames, string? error)
    {
        const string fullName = "RenamedBehavior.Script";
        var row = new JsonObject
        {
            ["fullName"] = fullName,
            ["name"] = "Script",
            ["typeId"] = CanonicalTypeId(fullName),
            ["callbackMask"] = 0,
            ["dimension"] = "general",
            ["formerNames"] = JsonNode.Parse(formerNames),
        };
        string behavior = new JsonObject
        {
            ["schemaVersion"] = ManifestSchema,
            ["behaviors"] = new JsonArray { row },
        }.ToJsonString();
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
            CreateAssembly("RenamedBehavior", ScriptManifest(fullName, 1), behaviorManifest: behavior)
        );

        if (error is not null)
        {
            WeaverException rejected = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([assembly]));
            Assert.Contains(error, rejected.Message, StringComparison.Ordinal);
            return;
        }
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([assembly]);
        JsonElement merged = Assert.Single(
            JsonDocument.Parse(artifacts.BehaviorManifest).RootElement.GetProperty("behaviors").EnumerateArray()
        );
        Assert.Equal(
            ["Old.Script", "Older.Script"],
            merged.GetProperty("formerNames").EnumerateArray().Select(name => name.GetString())
        );
    }

    [Fact]
    public void Merge_rejects_noncanonical_data_identity_and_field_keys()
    {
        ShippedAssemblyMetadata wrongIdentity = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "DataIdentity",
                ScriptManifest("DataIdentity.Script", 1),
                dataManifest: "{\"schemaVersion\":"
                    + ManifestSchema
                    + ",\"types\":[{\"fullName\":\"DataIdentity.Asset\",\"name\":\"Asset\",\"typeId\":1,\"fields\":"
                    + "[]}]}"
            )
        );
        WeaverException identityError = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([wrongIdentity])
        );
        Assert.Contains("noncanonical", identityError.Message, StringComparison.Ordinal);

        const string assetName = "DataField.Asset";
        string wrongFieldKey = JsonSerializer.Serialize(
            new
            {
                schemaVersion = ManifestSchema,
                types = new[]
                {
                    new
                    {
                        fullName = assetName,
                        name = "Asset",
                        typeId = CanonicalTypeId(assetName),
                        fields = new[]
                        {
                            new
                            {
                                name = "Count",
                                tomlKey = "count",
                                type = new { kind = "i32" },
                            },
                        },
                    },
                },
            }
        );
        ShippedAssemblyMetadata wrongField = ShippedMetadataCompiler.Extract(
            CreateAssembly("DataField", ScriptManifest("DataField.Script", 1), dataManifest: wrongFieldKey)
        );
        WeaverException fieldError = Assert.Throws<WeaverException>(() => ShippedMetadataCompiler.Merge([wrongField]));
        Assert.Contains("invalid field", fieldError.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("i8")]
    [InlineData("i16")]
    [InlineData("u8")]
    [InlineData("u16")]
    public void Merge_accepts_narrow_integer_descriptor_field_kinds(string kind)
    {
        const string scriptName = "NarrowKinds.Script";
        ulong typeId = CanonicalTypeId(scriptName);
        JsonObject descriptor = ValidDescriptorManifest(scriptName);
        descriptor["components"]![0]!["fields"]![0]!["ty"] = new JsonObject { ["kind"] = kind };
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(
            CreateAssembly(
                "NarrowKinds",
                ScriptManifest(scriptName, typeId),
                descriptorManifest: descriptor.ToJsonString()
            )
        );
        var merged = ShippedMetadataCompiler.Merge([assembly]);
        Assert.Contains($"\"kind\":\"{kind}\"", merged.DescriptorManifest, StringComparison.Ordinal);
    }
}
