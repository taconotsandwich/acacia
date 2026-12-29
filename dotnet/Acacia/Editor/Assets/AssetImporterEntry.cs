namespace Acacia.Editor.Assets;

/// <summary>A declared importer, its factory and its settings codec, as an editor declaration table lists it.</summary>
internal sealed record AssetImporterEntry(
    AssetImporterDescriptor Descriptor,
    Func<AssetImporter> Create,
    string? SettingsSchemaJson,
    Func<AssetImporter, Dictionary<string, object>> WriteSettings,
    Action<AssetImporter, Dictionary<string, object>> ApplySettings
);
