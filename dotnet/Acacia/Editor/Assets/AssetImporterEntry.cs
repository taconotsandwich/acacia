namespace Acacia.Editor.Assets;

/// <summary>A declared importer and how to create it, as an editor declaration table lists it.</summary>
internal sealed record AssetImporterEntry(AssetImporterDescriptor Descriptor, Func<AssetImporter> Create);
