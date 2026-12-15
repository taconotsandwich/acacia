using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestReferenceImplementer
{
    [JsonPropertyName("fullName")]
    public string? FullName { get; init; }

    [JsonPropertyName("typeId")]
    [JsonRequired]
    public ulong TypeId { get; init; }
}
