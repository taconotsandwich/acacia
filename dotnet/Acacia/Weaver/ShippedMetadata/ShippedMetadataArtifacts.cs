using System.Text.Json.Serialization;

namespace Acacia.Weaver.ShippedMetadata;

public sealed record ShippedMetadataArtifacts(
    byte[] FieldMap,
    string ScriptFields,
    string BehaviorManifest,
    string DataManifest,
    string DescriptorManifest,
    string BehaviorTaskManifest,
    string ZoneSchemaManifest,
    IReadOnlyList<ShippedMetadataTypeFingerprint> TypeFingerprints
);
