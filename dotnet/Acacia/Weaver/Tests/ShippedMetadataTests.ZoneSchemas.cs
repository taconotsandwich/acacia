using System.Text.Json;
using Acacia.Weaver.ShippedMetadata;
using Xunit;
using static Acacia.Weaver.ShippedMetadata.ShippedMetadataCompiler;

namespace Acacia.Weaver.Tests;

public sealed partial class ShippedMetadataTests
{
    private static ShippedAssemblyMetadata ZoneSchemaAssembly(string name, ulong typeId, string zoneSchemaManifest) =>
        new(
            name + ", Version=1.0.0.0",
            Guid.NewGuid(),
            [(byte)(typeId & 0xFF)],
            name + ".dll",
            new CanonicalAssemblyMetadata([], [], []),
            EmptyBehaviorManifest,
            EmptyDataManifest,
            EmptyDescriptorManifest,
            EmptyBehaviorTaskManifest,
            zoneSchemaManifest
        );

    [Fact]
    public void Merge_sorts_zone_schemas_and_writes_manifest_file()
    {
        string zulu = $$"""
            {
              "schemaVersion": {{ManifestSchema}},
              "schemas": [{
                "typeName": "game.Zulu",
                "resolveMode": "Ordered",
                "fields": [{
                  "name": "tint", "valueKind": "Color", "blend": "Lerp",
                  "label": "Tint", "units": "", "range": null, "enumValues": [],
                  "assetType": null, "nameScope": null
                }]
              }]
            }
            """;
        string alpha = $$"""
            {
              "schemaVersion": {{ManifestSchema}},
              "schemas": [{
                "typeName": "game.Alpha",
                "resolveMode": "Normalized",
                "fields": [{
                  "name": "lut", "valueKind": "AssetReference", "blend": "Step",
                  "label": "LUT", "units": "", "range": null, "enumValues": [],
                  "assetType": "acacia.image.texture", "nameScope": null
                }]
              }]
            }
            """;

        ShippedMetadataArtifacts merged = ShippedMetadataCompiler.Merge([
            ZoneSchemaAssembly("ZAsm", 9101, zulu),
            ZoneSchemaAssembly("AAsm", 9102, alpha),
        ]);

        using JsonDocument doc = JsonDocument.Parse(merged.ZoneSchemaManifest);
        JsonElement[] schemas = doc.RootElement.GetProperty("schemas").EnumerateArray().ToArray();
        Assert.Equal(2, schemas.Length);
        Assert.Equal("game.Alpha", schemas[0].GetProperty("typeName").GetString());
        Assert.Equal("game.Zulu", schemas[1].GetProperty("typeName").GetString());
    }

    [Theory]
    [InlineData("Bool", "Step")]
    [InlineData("Int", "Step")]
    [InlineData("UInt", "Step")]
    [InlineData("Float", "Lerp")]
    [InlineData("Vector2", "Lerp")]
    [InlineData("Vector3", "Lerp")]
    [InlineData("Vector4", "Lerp")]
    [InlineData("Color", "Lerp")]
    public void Merge_takes_every_plain_value_kind_a_zone_schema_declares(string kind, string blend)
    {
        string manifest = $$"""
            {
              "schemaVersion": {{ManifestSchema}},
              "schemas": [{
                "typeName": "game.Kind",
                "resolveMode": "Ordered",
                "fields": [{
                  "name": "value", "valueKind": "{{kind}}", "blend": "{{blend}}",
                  "label": "Value", "units": "", "range": null, "enumValues": [],
                  "assetType": null, "nameScope": null
                }]
              }]
            }
            """;

        ShippedMetadataArtifacts merged = ShippedMetadataCompiler.Merge([
            ZoneSchemaAssembly("KindZone", 9106, manifest),
        ]);

        using JsonDocument doc = JsonDocument.Parse(merged.ZoneSchemaManifest);
        JsonElement field = doc.RootElement.GetProperty("schemas")[0].GetProperty("fields")[0];
        Assert.Equal(kind, field.GetProperty("valueKind").GetString());
    }

    [Fact]
    public void Merge_rejects_conflicting_and_invalid_zone_schemas()
    {
        string duplicate = $$"""
            {"schemaVersion":{{ManifestSchema}},"schemas":[
                {"typeName":"game.Shared","resolveMode":"Ordered","fields":[]}
            ]}
            """;
        WeaverException conflict = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([
                ZoneSchemaAssembly("FirstZone", 9103, duplicate),
                ZoneSchemaAssembly("SecondZone", 9104, duplicate),
            ])
        );
        Assert.Contains("conflicts between assemblies", conflict.Message, StringComparison.Ordinal);

        string badBlend = $$"""
            {
              "schemaVersion": {{ManifestSchema}},
              "schemas": [{
                "typeName": "game.Bad",
                "resolveMode": "Ordered",
                "fields": [{
                  "name": "flag", "valueKind": "Bool", "blend": "Lerp",
                  "label": "Flag", "units": "", "range": null, "enumValues": [],
                  "assetType": null, "nameScope": null
                }]
              }]
            }
            """;
        WeaverException invalid = Assert.Throws<WeaverException>(() =>
            ShippedMetadataCompiler.Merge([ZoneSchemaAssembly("BadZone", 9105, badBlend)])
        );
        Assert.Contains("invalid blend", invalid.Message, StringComparison.Ordinal);
    }
}
