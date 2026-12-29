namespace Acacia.Editor.Assets;

/// <summary>
/// The source an <see cref="AssetImporter"/> analyzes and the additional source inputs
/// and asset dependencies it declares.
/// </summary>
public sealed class AssetImportAnalysisContext
{
    private readonly List<string> _sourceInputs = new();
    private readonly List<string> _dependencies = new();

    internal AssetImportAnalysisContext(string sourcePath, string assetPath)
    {
        SourcePath = sourcePath;
        AssetPath = assetPath;
    }

    /// <summary>Absolute path of the source file being analyzed.</summary>
    public string SourcePath { get; }

    /// <summary>
    /// Project-relative path of the asset being analyzed, such as <c>assets/data/items.csv</c>.
    /// </summary>
    public string AssetPath { get; }

    internal IReadOnlyList<string> SourceInputs => _sourceInputs;

    internal IReadOnlyList<string> Dependencies => _dependencies;

    /// <summary>
    /// Declares an additional source file read by the import: an absolute path or a path
    /// relative to the source file's folder. A file that does not exist yet is valid and
    /// triggers a reimport when created.
    /// </summary>
    public void AddSourceInput(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        _sourceInputs.Add(path);
    }

    /// <summary>
    /// Declares an asset dependency, such as <c>assets/data/items.csv</c>,
    /// <c>assets/data/items.csv#part</c>, or a URI with a scheme.
    /// </summary>
    public void AddDependency(string assetPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(assetPath);
        _dependencies.Add(assetPath);
    }
}
