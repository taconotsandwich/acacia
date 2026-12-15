using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

internal sealed class ManifestFixedField
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("rustType")]
    public string? RustType { get; init; }

    [JsonPropertyName("size")]
    [JsonRequired]
    public int Size { get; init; }

    [JsonPropertyName("align")]
    [JsonRequired]
    public int Align { get; init; }

    [JsonPropertyName("typeTag")]
    [JsonRequired]
    public int TypeTag { get; init; }

    [JsonPropertyName("replicated")]
    [JsonRequired]
    public bool Replicated { get; init; }

    [JsonPropertyName("predict")]
    [JsonRequired]
    public bool Predict { get; init; }

    [JsonPropertyName("interpolate")]
    [JsonRequired]
    public bool Interpolate { get; init; }

    [JsonPropertyName("hasInitializer")]
    [JsonRequired]
    public bool HasInitializer { get; init; }

    [JsonPropertyName("defaultValue")]
    public JsonElement DefaultValue { get; init; }

    [JsonPropertyName("memberPath")]
    public string[]? MemberPath { get; init; }

    [JsonPropertyName("formerNames")]
    public string[]? FormerNames { get; init; }

    [JsonPropertyName("referenceContract")]
    public ManifestReferenceContract? ReferenceContract { get; init; }
}
