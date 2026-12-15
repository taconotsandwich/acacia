using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestDocument
{
    [JsonPropertyName("schemaVersion")]
    [JsonRequired]
    public int SchemaVersion { get; init; }

    [JsonPropertyName("types")]
    public ManifestType[]? Types { get; init; }

    [JsonPropertyName("referenceTypes")]
    public ManifestType[]? ReferenceTypes { get; init; }
}
