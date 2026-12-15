namespace Acacia.Editor.Assets;

/// <summary>The source an <see cref="AssetImporter"/> reads and the asset data it writes.</summary>
public sealed class AssetImportContext
{
    private readonly List<AssetImportOutput> _outputs = new();
    private AssetImportOutput? _main;

    internal AssetImportContext(string sourcePath) => SourcePath = sourcePath;

    /// <summary>Absolute path of the source file being imported.</summary>
    public string SourcePath { get; }

    internal AssetImportOutput? Main => _main;

    internal IReadOnlyList<AssetImportOutput> Outputs => _outputs;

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
        if (_main is not null)
        {
            throw new InvalidOperationException("The import already set its main asset.");
        }

        _main = output;
    }

    private void Add(AssetImportOutput output)
    {
        if (_outputs.Any(existing => existing.Name == output.Name))
        {
            throw new InvalidOperationException($"The import already added sub-asset '{output.Name}'.");
        }

        _outputs.Add(output);
    }
}
