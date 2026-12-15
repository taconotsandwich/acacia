using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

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
        string? zoneSchemaManifestJson = null
    )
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
        TypeFingerprints = canonical
            .ScriptTypes.Select(type => new ShippedMetadataTypeFingerprint(
                type.FullName,
                type.TypeId,
                type.LayoutFingerprint,
                type.NetworkSchemaId,
                false
            ))
            .Concat(
                canonical.ReferenceTypes.Select(type => new ShippedMetadataTypeFingerprint(
                    type.FullName,
                    type.TypeId,
                    type.LayoutFingerprint,
                    type.NetworkSchemaId,
                    true
                ))
            )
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
