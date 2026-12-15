using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestReferenceContract
{
    [JsonPropertyName("declaredType")]
    public string? DeclaredType { get; init; }

    [JsonPropertyName("implementers")]
    public ManifestReferenceImplementer[]? Implementers { get; init; }
}
