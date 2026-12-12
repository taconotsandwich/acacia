using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Weaver;

public sealed record ShippedMetadataTypeFingerprint(
    string FullName,
    ulong TypeId,
    ulong LayoutFingerprint,
    ulong NetworkSchemaId,
    bool IsReferenceType);

public sealed class ShippedAssemblyMetadata
{
    internal ShippedAssemblyMetadata(
        string assemblyIdentity,
        Guid moduleVersionId,
        byte[] contentHash,
        string sourcePath,
        CanonicalAssemblyMetadata canonical,
        string behaviorManifestJson,
        string dataManifestJson,
        string descriptorManifestJson,
        string behaviorTaskManifestJson,
        string? zoneSchemaManifestJson = null)
    {
        AssemblyIdentity = assemblyIdentity;
        ModuleVersionId = moduleVersionId;
        ContentHash = contentHash;
        SourcePath = sourcePath;
        Canonical = canonical;
        BehaviorManifestJson = behaviorManifestJson;
        DataManifestJson = dataManifestJson;
        DescriptorManifestJson = descriptorManifestJson;
        BehaviorTaskManifestJson = behaviorTaskManifestJson;
        ZoneSchemaManifestJson = zoneSchemaManifestJson ?? ShippedMetadataCompiler.EmptyZoneSchemaManifest;
        TypeFingerprints = canonical.ScriptTypes
            .Select(type => new ShippedMetadataTypeFingerprint(
                type.FullName,
                type.TypeId,
                type.LayoutFingerprint,
                type.NetworkSchemaId,
                false))
            .Concat(canonical.ReferenceTypes.Select(type => new ShippedMetadataTypeFingerprint(
                type.FullName,
                type.TypeId,
                type.LayoutFingerprint,
                type.NetworkSchemaId,
                true)))
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();
    }

    public string AssemblyIdentity { get; }
    public Guid ModuleVersionId { get; }
    public byte[] ContentHash { get; }
    public string SourcePath { get; }
    public IReadOnlyList<ShippedMetadataTypeFingerprint> TypeFingerprints { get; }
    internal string BehaviorManifestJson { get; }
    internal string DataManifestJson { get; }
    internal string DescriptorManifestJson { get; }
    internal string BehaviorTaskManifestJson { get; }
    internal string ZoneSchemaManifestJson { get; }
    internal CanonicalAssemblyMetadata Canonical { get; }
}

public sealed record ShippedMetadataArtifacts(
    byte[] FieldMap,
    string ScriptFields,
    string BehaviorManifest,
    string DataManifest,
    string DescriptorManifest,
    string BehaviorTaskManifest,
    string ZoneSchemaManifest,
    IReadOnlyList<ShippedMetadataTypeFingerprint> TypeFingerprints);

internal sealed record CanonicalAssemblyMetadata(
    IReadOnlyList<CanonicalTypeMetadata> ScriptTypes,
    IReadOnlyList<CanonicalTypeMetadata> ReferenceTypes,
    IReadOnlyList<CanonicalReferenceContract> ReferenceContracts);

internal sealed record CanonicalTypeMetadata(
    string FullName,
    ulong TypeId,
    IReadOnlyList<CanonicalFixedField> FixedFields,
    IReadOnlyList<CanonicalDynamicField> DynamicFields,
    IReadOnlyList<CanonicalAggregateField> AggregateFields,
    CanonicalStructLayout Layout,
    ulong LayoutFingerprint,
    ulong NetworkSchemaId,
    byte[] LayoutSignature,
    string WovenFieldTable,
    IReadOnlyDictionary<string, uint> FieldIds,
    bool IsReferenceType);

internal sealed record CanonicalFixedField(
    string Name,
    string RustType,
    IReadOnlyList<string> MemberPath,
    int Size,
    int Align,
    byte TypeTag,
    bool Replicated,
    bool Predict,
    bool Interpolate,
    bool HasInitializer,
    JsonElement DefaultValue,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<string> FormerNames);

internal sealed record CanonicalDynamicField(
    string Name,
    IReadOnlyList<string> MemberPath,
    byte Kind,
    byte ElementTag,
    byte KeyTag,
    byte ValueTag,
    bool Replicated,
    bool Predict,
    bool Interpolate,
    bool HasInitializer,
    JsonElement DefaultValue,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<CanonicalAggregateLeaf> ElementLayout,
    IReadOnlyList<CanonicalAggregateLeaf> KeyLayout,
    IReadOnlyList<CanonicalAggregateLeaf> ValueLayout,
    IReadOnlyList<string> FormerNames);

internal sealed record CanonicalAggregateLeaf(
    string Path,
    byte Tag,
    CanonicalReferenceContract? ReferenceContract,
    IReadOnlyList<string> FormerNames)
{
    internal string[] PathSegments { get; } = Path.Split('.');
}

internal sealed record CanonicalAggregateField(
    string Name,
    IReadOnlyList<string> MemberPath,
    string TypeName,
    bool IsValueType);

internal sealed record CanonicalReferenceContract(
    string DeclaredType,
    IReadOnlyList<CanonicalReferenceImplementer> Implementers);

internal sealed record CanonicalReferenceImplementer(string FullName, ulong TypeId);

internal sealed record CanonicalFieldLayout(int Offset, CanonicalFixedField Field);

internal sealed record CanonicalStructLayout(
    int Size,
    int Alignment,
    IReadOnlyList<CanonicalFieldLayout> Fields);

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

internal sealed class ManifestType
{
    [JsonPropertyName("fullName")]
    public string? FullName { get; init; }

    [JsonPropertyName("typeId")]
    [JsonRequired]
    public ulong TypeId { get; init; }

    [JsonPropertyName("factoryEligible")]
    public bool? FactoryEligible { get; init; }

    [JsonPropertyName("fixedFields")]
    public ManifestFixedField[]? FixedFields { get; init; }

    [JsonPropertyName("dynamicFields")]
    public ManifestDynamicField[]? DynamicFields { get; init; }

    [JsonPropertyName("aggregateFields")]
    public ManifestAggregateField[]? AggregateFields { get; init; }
}

internal sealed class ManifestAggregateField
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("memberPath")]
    public string[]? MemberPath { get; init; }

    [JsonPropertyName("typeName")]
    public string? TypeName { get; init; }

    [JsonPropertyName("isValueType")]
    [JsonRequired]
    public bool IsValueType { get; init; }
}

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

internal sealed class ManifestDynamicField
{
    [JsonPropertyName("name")]
    public string? Name { get; init; }

    [JsonPropertyName("kind")]
    [JsonRequired]
    public int Kind { get; init; }

    [JsonPropertyName("elementTag")]
    [JsonRequired]
    public int ElementTag { get; init; }

    [JsonPropertyName("keyTag")]
    [JsonRequired]
    public int KeyTag { get; init; }

    [JsonPropertyName("valueTag")]
    [JsonRequired]
    public int ValueTag { get; init; }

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

    [JsonPropertyName("elementLayout")]
    public ManifestAggregateLeaf[]? ElementLayout { get; init; }

    [JsonPropertyName("keyLayout")]
    public ManifestAggregateLeaf[]? KeyLayout { get; init; }

    [JsonPropertyName("valueLayout")]
    public ManifestAggregateLeaf[]? ValueLayout { get; init; }
}

internal sealed class ManifestAggregateLeaf
{
    [JsonPropertyName("path")]
    public string? Path { get; init; }

    [JsonPropertyName("tag")]
    [JsonRequired]
    public int Tag { get; init; }

    [JsonPropertyName("referenceContract")]
    public ManifestReferenceContract? ReferenceContract { get; init; }

    [JsonPropertyName("formerNames")]
    public string[]? FormerNames { get; init; }
}

internal sealed class ManifestReferenceContract
{
    [JsonPropertyName("declaredType")]
    public string? DeclaredType { get; init; }

    [JsonPropertyName("implementers")]
    public ManifestReferenceImplementer[]? Implementers { get; init; }
}

internal sealed class ManifestReferenceImplementer
{
    [JsonPropertyName("fullName")]
    public string? FullName { get; init; }

    [JsonPropertyName("typeId")]
    [JsonRequired]
    public ulong TypeId { get; init; }
}
