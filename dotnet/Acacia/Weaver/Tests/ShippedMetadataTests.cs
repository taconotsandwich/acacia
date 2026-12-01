using System.Text;
using System.Text.Json.Nodes;
using Acacia.Shared;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    [Fact]
    public void Extract_reads_the_actual_post_weave_engine_IL()
    {
        ShippedAssemblyMetadata metadata = ShippedMetadataCompiler.Extract(
            Path.Combine(AppContext.BaseDirectory, "Acacia.Engine.dll"));

        Assert.All(metadata.TypeFingerprints, type => Assert.NotEqual(0UL, type.LayoutFingerprint));
    }

    [Fact]
    public void Extract_requires_the_exact_current_weave_marker()
    {
        string path = CreateAssembly(
            "UnwovenMetadata",
            ScriptManifest("Game.UnwovenScript", 11),
            markerVersion: null);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Extract(path));

        Assert.Contains("is not woven", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_rejects_woven_fingerprint_disagreement()
    {
        string path = CreateAssembly(
            "WrongFingerprint",
            ScriptManifest("Game.WrongFingerprintScript", 12),
            fingerprintDelta: 1);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Extract(path));

        Assert.Contains("layout fingerprint mismatch", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_rejects_woven_field_table_disagreement()
    {
        string path = CreateAssembly(
            "WrongFieldTable",
            ScriptManifest("Game.WrongFieldTableScript", 13),
            replaceFieldTable: "1:Other:0:4:1");

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Extract(path));

        Assert.Contains("woven field table disagrees", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Extract_reads_v1_dotted_aggregate_layout_paths()
    {
        ShippedAssemblyMetadata metadata = ShippedMetadataCompiler.Extract(CreateAssembly(
            "AggregateLayout",
            AggregateManifest("Game.AggregateScript", 14)));

        Assert.Single(metadata.TypeFingerprints);
        Assert.NotEqual(0UL, metadata.TypeFingerprints[0].LayoutFingerprint);
    }

    [Fact]
    public void Merge_is_byte_stable_across_assembly_input_order()
    {
        ShippedAssemblyMetadata alpha = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Alpha.Game",
            ScriptManifest("Alpha.PlayerScript", 21)));
        ShippedAssemblyMetadata beta = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Beta.Game",
            ScriptManifest("Beta.PlayerScript", 22)));

        ShippedMetadataArtifacts forward = ShippedMetadataCompiler.Merge([alpha, beta]);
        ShippedMetadataArtifacts reverse = ShippedMetadataCompiler.Merge([beta, alpha]);

        Assert.Equal(forward.FieldMap, reverse.FieldMap);
        Assert.Equal(forward.ScriptFields, reverse.ScriptFields);
        Assert.Equal(forward.BehaviorManifest, reverse.BehaviorManifest);
        Assert.Equal(forward.DataManifest, reverse.DataManifest);
        Assert.Equal(forward.DescriptorManifest, reverse.DescriptorManifest);
        Assert.Equal("ACSF", Encoding.ASCII.GetString(forward.FieldMap, 0, 4));
        Assert.Equal(
            ShippedMetadataCompiler.FieldMapV1,
            BitConverter.ToUInt16(forward.FieldMap, 4));
        Assert.Equal(2, forward.TypeFingerprints.Count);
        Assert.Equal(
            forward.TypeFingerprints[0].LayoutFingerprint,
            forward.TypeFingerprints[1].LayoutFingerprint);
        Assert.Contains(
            $"PlayerScript_{CanonicalTypeId("Alpha.PlayerScript"):x16}Fields",
            forward.ScriptFields);
        Assert.Contains(
            $"PlayerScript_{CanonicalTypeId("Beta.PlayerScript"):x16}Fields",
            forward.ScriptFields);
    }

    [Fact]
    public void Merge_unions_cross_assembly_reference_contract_implementers()
    {
        string firstReference = "Contracts.FirstPayload";
        string secondReference = "Contracts.SecondPayload";
        ShippedAssemblyMetadata first = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Contracts.First",
            ReplicatedReferenceManifest("Contracts.FirstScript", 31, firstReference)));
        ShippedAssemblyMetadata second = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Contracts.Second",
            ReplicatedReferenceManifest("Contracts.SecondScript", 32, secondReference)));

        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([second, first]);
        ulong[] networkSchemaIds = artifacts.TypeFingerprints
            .Where(type => !type.IsReferenceType)
            .Select(type => type.NetworkSchemaId)
            .ToArray();
        Assert.Equal(2, networkSchemaIds.Length);
        Assert.DoesNotContain(0UL, networkSchemaIds);
        Assert.Single(networkSchemaIds.Distinct());
        using var reader = new BinaryReader(
            new MemoryStream(artifacts.FieldMap),
            Encoding.UTF8,
            leaveOpen: false);
        Assert.Equal("ACSF", Encoding.ASCII.GetString(reader.ReadBytes(4)));
        Assert.Equal(ShippedMetadataCompiler.FieldMapV1, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal("Contracts.IPayload", ReadString(reader));
        Assert.Equal(2, reader.ReadUInt16());
        Assert.Equal(firstReference, ReadString(reader));
        Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes(firstReference)), reader.ReadUInt64());
        Assert.Equal(secondReference, ReadString(reader));
        Assert.Equal(XxHash64.Hash(Encoding.UTF8.GetBytes(secondReference)), reader.ReadUInt64());
        Assert.Equal(2, reader.ReadUInt16());
        Assert.Equal(CanonicalTypeId("Contracts.FirstScript"), reader.ReadUInt64());
        Assert.NotEqual(0UL, reader.ReadUInt64());
        Assert.Equal(networkSchemaIds[0], reader.ReadUInt64());
        Assert.Equal(8U, reader.ReadUInt32());
        Assert.Equal(8U, reader.ReadUInt32());
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(20, reader.ReadByte());
        Assert.Equal(1, reader.ReadByte());
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal("Payload", ReadString(reader));
    }

    [Fact]
    public void Merge_deduplicates_exact_copies_and_rejects_conflicting_identity()
    {
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Duplicate.Game",
            ScriptManifest("Duplicate.Script", 41)));

        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([assembly, assembly]);
        Assert.Single(artifacts.TypeFingerprints);

        var conflict = new ShippedAssemblyMetadata(
            assembly.AssemblyIdentity,
            Guid.NewGuid(),
            [9],
            "conflicting-copy.dll",
            assembly.Canonical,
            assembly.BehaviorManifestJson,
            assembly.DataManifestJson,
            assembly.DescriptorManifestJson,
            assembly.BehaviorTaskManifestJson);
        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([assembly, conflict]));

        Assert.Contains("conflicting", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Merge_allows_repeated_fingerprints_only_for_identical_signatures()
    {
        CanonicalTypeMetadata first = SyntheticType("Collision.First", 51, [1], 99);
        CanonicalTypeMetadata second = SyntheticType("Collision.Second", 52, [2], 99);
        var firstAssembly = new ShippedAssemblyMetadata(
            "Collision.First, Version=1.0.0.0",
            Guid.NewGuid(),
            [1],
            "first.dll",
            new CanonicalAssemblyMetadata([first], [], []),
            EmptyBehaviorManifest,
            EmptyDataManifest,
            EmptyDescriptorManifest,
            EmptyBehaviorTaskManifest);
        var secondAssembly = new ShippedAssemblyMetadata(
            "Collision.Second, Version=1.0.0.0",
            Guid.NewGuid(),
            [2],
            "second.dll",
            new CanonicalAssemblyMetadata([second], [], []),
            EmptyBehaviorManifest,
            EmptyDataManifest,
            EmptyDescriptorManifest,
            EmptyBehaviorTaskManifest);

        WeaverException error = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([firstAssembly, secondAssembly]));

        Assert.Contains("distinct shipped layouts collide", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void Field_map_v1_carries_each_woven_layout_and_network_fingerprint()
    {
        ShippedAssemblyMetadata assembly = ShippedMetadataCompiler.Extract(CreateAssembly(
            "Fingerprint.Game",
            ScriptManifest("Fingerprint.Script", 61)));

        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Merge([assembly]);
        using var reader = new BinaryReader(
            new MemoryStream(artifacts.FieldMap),
            Encoding.UTF8,
            leaveOpen: false);
        Assert.Equal("ACSF", Encoding.ASCII.GetString(reader.ReadBytes(4)));
        Assert.Equal(ShippedMetadataCompiler.FieldMapV1, reader.ReadUInt16());
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(CanonicalTypeId("Fingerprint.Script"), reader.ReadUInt64());
        Assert.Equal(assembly.TypeFingerprints.Single().LayoutFingerprint, reader.ReadUInt64());
        Assert.Equal(assembly.TypeFingerprints.Single().NetworkSchemaId, reader.ReadUInt64());
    }

    [Fact]
    public void Field_map_v1_preserves_aggregate_layouts_and_defaults()
    {
        JsonObject type = TypeJson("Metadata.ComplexScript", 76, false, new JsonArray
        {
            FixedFieldJson("Count", 1, "i32", 4, 4, null),
        });
        JsonObject fixedField = type["fixedFields"]!.AsArray()[0]!.AsObject();
        fixedField["hasInitializer"] = true;
        fixedField["defaultValue"] = 7;
        fixedField["formerNames"] = new JsonArray("Total");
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
                ["hasInitializer"] = true,
                ["defaultValue"] = new JsonArray(),
                ["memberPath"] = new JsonArray("Values"),
                ["formerNames"] = new JsonArray("Items", "Entries"),
                ["referenceContract"] = null,
                ["elementLayout"] = new JsonArray
                {
                    new JsonObject
                    {
                        ["path"] = "Nested.Value",
                        ["tag"] = 1,
                        ["referenceContract"] = null,
                        ["formerNames"] = new JsonArray("Nested.Amount", "Inner.Value"),
                    },
                },
                ["keyLayout"] = new JsonArray(),
                ["valueLayout"] = new JsonArray(),
            },
        };
        string manifest = new JsonObject
        {
            ["schemaVersion"] = 1,
            ["referenceTypes"] = new JsonArray(),
            ["types"] = new JsonArray { type },
        }.ToJsonString();
        ShippedMetadataArtifacts artifacts = ShippedMetadataCompiler.Compile([
            CreateAssembly("ComplexMetadata", manifest),
        ]);
        using var reader = new BinaryReader(
            new MemoryStream(artifacts.FieldMap),
            Encoding.UTF8,
            leaveOpen: false);

        Assert.Equal("ACSF", Encoding.ASCII.GetString(reader.ReadBytes(4)));
        Assert.Equal(ShippedMetadataCompiler.FieldMapV1, reader.ReadUInt16());
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(CanonicalTypeId("Metadata.ComplexScript"), reader.ReadUInt64());
        Assert.NotEqual(0UL, reader.ReadUInt64());
        Assert.Equal(0UL, reader.ReadUInt64());
        Assert.Equal(4U, reader.ReadUInt32());
        Assert.Equal(4U, reader.ReadUInt32());
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadByte());
        Assert.Equal(0, reader.ReadByte());
        Assert.Equal(ushort.MaxValue, reader.ReadUInt16());
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal("Count", ReadString(reader));
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal("Total", ReadString(reader));
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadByte());
        Assert.Equal(19, reader.ReadByte());
        Assert.Equal(0, reader.ReadByte());
        Assert.Equal(0, reader.ReadByte());
        Assert.Equal(0, reader.ReadByte());
        Assert.Equal(ushort.MaxValue, reader.ReadUInt16());
        Assert.Equal("Values", ReadString(reader));
        Assert.Equal(2, reader.ReadUInt16());
        Assert.Equal("Items", ReadString(reader));
        Assert.Equal("Entries", ReadString(reader));
        Assert.Equal(1, reader.ReadUInt16());
        Assert.Equal(1, reader.ReadByte());
        Assert.Equal(ushort.MaxValue, reader.ReadUInt16());
        Assert.Equal("Nested.Value", ReadString(reader));
        Assert.Equal(2, reader.ReadUInt16());
        Assert.Equal("Nested.Amount", ReadString(reader));
        Assert.Equal("Inner.Value", ReadString(reader));
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(0, reader.ReadUInt16());
        uint defaultsLength = reader.ReadUInt32();
        Assert.Equal(
            "{\"Count\":7,\"Values\":[]}",
            Encoding.UTF8.GetString(reader.ReadBytes(checked((int)defaultsLength))));
        Assert.Equal(0, reader.ReadUInt16());
        Assert.Equal(reader.BaseStream.Length, reader.BaseStream.Position);
    }

    [Fact]
    public void Network_schema_identity_is_selected_shape_and_policy_only()
    {
        CanonicalTypeMetadata baseline = Parse(false, false, false);
        CanonicalTypeMetadata predicted = Parse(true, false, false);
        CanonicalTypeMetadata selectedShapeChanged = Parse(false, true, false);
        CanonicalTypeMetadata interpolated = Parse(false, true, false, true);
        CanonicalTypeMetadata localShapeAdded = Parse(false, false, true);

        Assert.Equal(selectedShapeChanged.LayoutFingerprint, interpolated.LayoutFingerprint);
        Assert.NotEqual(selectedShapeChanged.NetworkSchemaId, interpolated.NetworkSchemaId);
        Assert.Throws<WeaverException>(() => Parse(false, false, false, true));
        Assert.NotEqual(0UL, baseline.NetworkSchemaId);
        Assert.Equal(baseline.LayoutFingerprint, predicted.LayoutFingerprint);
        Assert.NotEqual(baseline.NetworkSchemaId, predicted.NetworkSchemaId);
        Assert.NotEqual(baseline.LayoutFingerprint, selectedShapeChanged.LayoutFingerprint);
        Assert.NotEqual(baseline.NetworkSchemaId, selectedShapeChanged.NetworkSchemaId);
        Assert.NotEqual(baseline.LayoutFingerprint, localShapeAdded.LayoutFingerprint);
        Assert.Equal(baseline.NetworkSchemaId, localShapeAdded.NetworkSchemaId);

        static CanonicalTypeMetadata Parse(
            bool predict,
            bool selectedShapeChanged,
            bool addLocalField,
            bool interpolate = false)
        {
            JsonObject selected = selectedShapeChanged
                ? FixedFieldJson("Health", 0, "f32", 4, 4, null)
                : FixedFieldJson("Health", 1, "i32", 4, 4, null);
            selected["replicated"] = true;
            selected["predict"] = predict;
            selected["interpolate"] = interpolate;
            var fields = new JsonArray { selected };
            if (addLocalField)
                fields.Add(FixedFieldJson("LocalOnly", 1, "i32", 4, 4, null));
            string manifest = new JsonObject
            {
                ["schemaVersion"] = 1,
                ["referenceTypes"] = new JsonArray(),
                ["types"] = new JsonArray
                {
                    TypeJson("Metadata.NetworkShape", 1, false, fields),
                },
            }.ToJsonString();
            return Assert.Single(ShippedMetadataCanonicalizer.Parse(
                manifest,
                "Metadata.NetworkShape").ScriptTypes);
        }
    }

    [Fact]
    public void Former_names_stay_out_of_the_layout_and_network_identity()
    {
        CanonicalTypeMetadata plain = Parse([]);
        CanonicalTypeMetadata renamed = Parse(["hp", "Life"]);

        Assert.Empty(plain.FixedFields.Single().FormerNames);
        Assert.Equal(["hp", "Life"], renamed.FixedFields.Single().FormerNames);
        Assert.Empty(plain.DynamicFields.Single().ElementLayout.Single().FormerNames);
        Assert.Equal(["hp", "Life"], renamed.DynamicFields.Single().ElementLayout.Single().FormerNames);
        Assert.Equal(plain.LayoutFingerprint, renamed.LayoutFingerprint);
        Assert.Equal(plain.NetworkSchemaId, renamed.NetworkSchemaId);
        Assert.Equal(plain.LayoutSignature, renamed.LayoutSignature);

        static CanonicalTypeMetadata Parse(string[] formerNames)
        {
            JsonObject health = FixedFieldJson("Health", 1, "i32", 4, 4, null);
            health["replicated"] = true;
            var leaf = new JsonObject
            {
                ["path"] = "Stats.Health",
                ["tag"] = 1,
                ["referenceContract"] = null,
            };
            if (formerNames.Length != 0)
            {
                health["formerNames"] = new JsonArray(formerNames.Select(name => (JsonNode?)name).ToArray());
                leaf["formerNames"] = new JsonArray(formerNames.Select(name => (JsonNode?)name).ToArray());
            }
            JsonObject type = TypeJson("Metadata.RenamedShape", 1, false, new JsonArray { health });
            type["dynamicFields"] = new JsonArray
            {
                new JsonObject
                {
                    ["name"] = "Values",
                    ["kind"] = 1,
                    ["elementTag"] = 19,
                    ["keyTag"] = 0,
                    ["valueTag"] = 0,
                    ["replicated"] = true,
                    ["predict"] = false,
                    ["interpolate"] = false,
                    ["hasInitializer"] = false,
                    ["defaultValue"] = null,
                    ["memberPath"] = new JsonArray("Values"),
                    ["referenceContract"] = null,
                    ["elementLayout"] = new JsonArray { leaf },
                    ["keyLayout"] = new JsonArray(),
                    ["valueLayout"] = new JsonArray(),
                },
            };
            string manifest = new JsonObject
            {
                ["schemaVersion"] = 1,
                ["referenceTypes"] = new JsonArray(),
                ["types"] = new JsonArray { type },
            }.ToJsonString();
            return Assert.Single(ShippedMetadataCanonicalizer.Parse(
                manifest,
                "Metadata.RenamedShape").ScriptTypes);
        }
    }
}
