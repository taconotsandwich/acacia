namespace Acacia.Editor.Assets;

/// <summary>
/// Declares an <see cref="AssetImporter"/> that owns source files with the given
/// extensions. The import worker runs it; changing <see cref="Version"/>
/// reimports every asset it produced.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class AssetImporterAttribute : Attribute
{
    public AssetImporterAttribute(string id) => Id = id;

    /// <summary>Lowercase id, unique across every importer the project loads.</summary>
    public string Id { get; }

    /// <summary>The importer's algorithm version, starting at 1.</summary>
    public int Version { get; set; } = 1;

    /// <summary>The source file extensions the importer owns, with or without the leading dot.</summary>
    public string[] Extensions { get; set; } = Array.Empty<string>();
}

/// <summary>
/// Turns one source file into imported asset data. An importer is a pure
/// function of its source: it runs in the import worker, away from the editor,
/// so editor-only APIs such as selection, windows and undo throw there.
/// </summary>
public abstract class AssetImporter
{
    public abstract void Import(AssetImportContext context);
}

/// <summary>The source an <see cref="AssetImporter"/> reads and the asset data it writes.</summary>
public sealed class AssetImportContext
{
    private readonly List<AssetImportOutput> outputs = new();
    private AssetImportOutput? main;

    internal AssetImportContext(string sourcePath) => SourcePath = sourcePath;

    /// <summary>Absolute path of the source file being imported.</summary>
    public string SourcePath { get; }

    internal AssetImportOutput? Main => main;

    internal IReadOnlyList<AssetImportOutput> Outputs => outputs;

    /// <summary>Sets the imported asset's text. Every import sets its main asset exactly once.</summary>
    public void SetMain(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        SetMain(new AssetImportOutput(null, true, System.Text.Encoding.UTF8.GetBytes(text)));
    }

    /// <summary>Sets the imported asset's bytes. Every import sets its main asset exactly once.</summary>
    public void SetMain(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        SetMain(new AssetImportOutput(null, false, (byte[])bytes.Clone()));
    }

    /// <summary>Adds a text sub-asset, addressed as <c>source#name</c>.</summary>
    public void Add(string name, string text)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(text);
        Add(new AssetImportOutput(name, true, System.Text.Encoding.UTF8.GetBytes(text)));
    }

    /// <summary>Adds a binary sub-asset, addressed as <c>source#name</c>.</summary>
    public void Add(string name, byte[] bytes)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(bytes);
        Add(new AssetImportOutput(name, false, (byte[])bytes.Clone()));
    }

    private void SetMain(AssetImportOutput output)
    {
        if (main is not null)
        {
            throw new InvalidOperationException("The import already set its main asset.");
        }

        main = output;
    }

    private void Add(AssetImportOutput output)
    {
        if (outputs.Any(existing => existing.Name == output.Name))
        {
            throw new InvalidOperationException($"The import already added sub-asset '{output.Name}'.");
        }

        outputs.Add(output);
    }
}

internal sealed record AssetImportOutput(string? Name, bool IsText, byte[] Data);

/// <summary>A declared importer and how to create it, as an editor declaration table lists it.</summary>
internal sealed record AssetImporterEntry(AssetImporterDescriptor Descriptor, Func<AssetImporter> Create);
