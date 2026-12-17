namespace Acacia.Editor.Assets;

/// <summary>
/// Declares an <see cref="AssetImporter"/> that owns source files with the given
/// extensions. The import worker runs it; changing <see cref="Version"/>
/// reimports every asset it produced.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Marks C# importer classes; Rust declares no importer attribute.")]
public sealed class AssetImporterAttribute : Attribute
{
    public AssetImporterAttribute(string id) => Id = id;

    /// <summary>Lowercase id, unique across every importer the project loads.</summary>
    public string Id { get; }

    /// <summary>The importer's algorithm version, starting at 1.</summary>
    public int Version { get; set; }

    /// <summary>The source file extensions the importer owns, with or without the leading dot.</summary>
    public string[] Extensions { get; set; } = Array.Empty<string>();
}
