namespace Acacia.Editor.Assets;

/// <summary>
/// Declares an <see cref="AssetImporter"/> that owns source files with the given
/// extensions. The import worker runs it; changing <see cref="Version"/>
/// reimports every asset it produced, while rebuilding code at the same
/// <see cref="Version"/> keeps existing results until a reimport.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class AssetImporterAttribute : Attribute
{
    public AssetImporterAttribute(string id) => Id = id;

    /// <summary>Lowercase id, unique across every importer the project loads.</summary>
    public string Id { get; }

    /// <summary>
    /// The importer's version, any text without surrounding whitespace. Rebuilding code
    /// without changing it keeps existing results until a reimport.
    /// </summary>
    public string Version { get; set; } = "0";

    /// <summary>The source file extensions the importer owns, with or without the leading dot.</summary>
    public string[] Extensions { get; set; } = Array.Empty<string>();
}
