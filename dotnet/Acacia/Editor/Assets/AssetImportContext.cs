using System.Reflection;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Assets;

/// <summary>The source an <see cref="AssetImporter"/> reads and the asset data it writes.</summary>
public sealed class AssetImportContext
{
    private readonly List<AssetImportOutput> _outputs = new();
    private readonly Func<string, byte[]>? _readDependency;
    private readonly Action<string, long, long?>? _reportProgress;
    private readonly int _ownerThreadId;
    private AssetImportOutput? _main;
    private bool _active = true;

    internal AssetImportContext(
        string sourcePath,
        string assetPath = "",
        IReadOnlyList<string>? sourceInputs = null,
        CancellationToken cancellationToken = default,
        Func<string, byte[]>? readDependency = null,
        Action<string, long, long?>? reportProgress = null
    )
    {
        SourcePath = sourcePath;
        AssetPath = assetPath;
        SourceInputs = sourceInputs is null ? Array.Empty<string>() : sourceInputs.ToArray();
        CancellationToken = cancellationToken;
        _readDependency = readDependency;
        _reportProgress = reportProgress;
        _ownerThreadId = Environment.CurrentManagedThreadId;
    }

    /// <summary>Absolute path of the source file being imported.</summary>
    public string SourcePath { get; }

    /// <summary>
    /// Project-relative path of the asset being imported, such as <c>assets/data/items.csv</c>.
    /// </summary>
    public string AssetPath { get; }

    /// <summary>
    /// Absolute paths of the additional source inputs declared by
    /// <see cref="AssetImporter.Analyze"/>.
    /// </summary>
    public IReadOnlyList<string> SourceInputs { get; }

    /// <summary>Signaled when the import batch is cancelled.</summary>
    public CancellationToken CancellationToken { get; }

    internal AssetImportOutput? Main => _main;

    internal IReadOnlyList<AssetImportOutput> Outputs => _outputs;

    internal void Finish() => _active = false;

    /// <summary>
    /// Reads the imported bytes of a dependency declared during <see cref="AssetImporter.Analyze"/>,
    /// addressed as <c>assets/data/items.csv</c>, <c>assets/data/items.csv#part</c>, or a URI with a scheme.
    /// </summary>
    public byte[] ReadDependency(string assetPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(assetPath);
        EnsureActiveOnOwnerThread(nameof(ReadDependency));
        if (_readDependency is null)
        {
            throw new InvalidOperationException(
                $"Asset dependency '{assetPath}' was not declared by Analyze or cannot be read in this context."
            );
        }

        return _readDependency(assetPath);
    }

    /// <summary>
    /// Reports progress for the running import. Must be called on the thread running
    /// <see cref="AssetImporter.Import"/> before it returns.
    /// </summary>
    public void ReportProgress(string stage, long completed, long? total = null)
    {
        ArgumentNullException.ThrowIfNull(stage);
        EnsureActiveOnOwnerThread(nameof(ReportProgress));
        _reportProgress?.Invoke(stage, completed, total);
    }

    /// <summary>Sets the imported asset's text. Every import sets its main asset exactly once.</summary>
    public void SetMain(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        SetMain(new AssetImportOutput(null, "text", null, System.Text.Encoding.UTF8.GetBytes(text)));
    }

    /// <summary>Sets the imported asset's bytes. Every import sets its main asset exactly once.</summary>
    public void SetMain(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        SetMain(new AssetImportOutput(null, "bytes", null, (byte[])bytes.Clone()));
    }

    /// <summary>
    /// Sets the imported asset as a typed <see cref="AcaciaDataAsset"/>, written by its runtime
    /// type's codec with the same bytes as an equivalent <c>.acaciadata</c> file. Data asset
    /// types declared in an editor assembly are refused because they cannot load in a game.
    /// </summary>
    public void SetMain(AcaciaDataAsset data)
    {
        var (typeName, bytes) = EncodeDataAsset(data);
        SetMain(new AssetImportOutput(null, "data", typeName, bytes));
    }

    /// <summary>Adds a text sub-asset, addressed as <c>source#name</c>.</summary>
    public void Add(string name, string text)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(text);
        Add(new AssetImportOutput(name, "text", null, System.Text.Encoding.UTF8.GetBytes(text)));
    }

    /// <summary>Adds a binary sub-asset, addressed as <c>source#name</c>.</summary>
    public void Add(string name, byte[] bytes)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(bytes);
        Add(new AssetImportOutput(name, "bytes", null, (byte[])bytes.Clone()));
    }

    /// <summary>
    /// Adds a typed <see cref="AcaciaDataAsset"/> sub-asset, addressed as <c>source#name</c>,
    /// written by its runtime type's codec. Data asset types declared in an editor assembly are
    /// refused because they cannot load in a game.
    /// </summary>
    public void Add(string name, AcaciaDataAsset data)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        var (typeName, bytes) = EncodeDataAsset(data);
        Add(new AssetImportOutput(name, "data", typeName, bytes));
    }

    private static (string TypeName, byte[] Bytes) EncodeDataAsset(AcaciaDataAsset data)
    {
        ArgumentNullException.ThrowIfNull(data);
        var runtimeType = data.GetType();
        if (IsEditorAssembly(runtimeType.Assembly))
        {
            throw new InvalidOperationException(
                $"Data asset type '{runtimeType.FullName}' is declared in editor assembly "
                    + $"'{runtimeType.Assembly.GetName().Name}' and cannot load in a game. "
                    + "Declare data asset types in a game assembly."
            );
        }

        if (!DataBridge.TryGetTypeName(runtimeType, out var typeName))
        {
            throw new InvalidOperationException(
                $"Data asset type '{runtimeType.FullName}' is not registered as a runtime data asset type."
            );
        }

        var table = TreeSerializer.WriteDataAsset(data);
        table["type"] = typeName;
        return (typeName, BinaryValueWriter.EncodeTable(table));
    }

    private static bool IsEditorAssembly(Assembly assembly)
    {
        if (assembly == typeof(AssetImporter).Assembly)
        {
            return true;
        }

        var editorName = typeof(AssetImporter).Assembly.GetName().Name;
        var referencesEditor = assembly
            .GetReferencedAssemblies()
            .Any(reference => string.Equals(reference.Name, editorName, StringComparison.Ordinal));
        if (!referencesEditor)
        {
            return false;
        }

        return assembly.GetCustomAttribute<AcaciaWeavedAttribute>() is null;
    }

    private void EnsureActiveOnOwnerThread(string member)
    {
        if (!_active)
        {
            throw new InvalidOperationException($"{member} cannot be called after Import has returned.");
        }

        if (Environment.CurrentManagedThreadId != _ownerThreadId)
        {
            throw new InvalidOperationException($"{member} must be called on the thread running Import.");
        }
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
