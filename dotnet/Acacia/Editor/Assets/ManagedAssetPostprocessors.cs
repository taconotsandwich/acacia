using System.Text.Json;

namespace Acacia.Editor.Assets;

/// <summary>
/// The <see cref="AssetPostprocessor"/> subclasses of the loaded editor code,
/// in the order they run: <c>[ExecutionOrder]</c>, then the order the
/// generated tables list them in.
/// </summary>
internal sealed class ManagedAssetPostprocessors
{
    private readonly EditorAssetPostprocessorEntry[] _postprocessors;

    public ManagedAssetPostprocessors(IEnumerable<EditorAssetPostprocessorEntry> entries)
    {
        _postprocessors = entries.OrderBy(entry => entry.Order).ToArray();
    }

    public static ManagedAssetPostprocessors Empty { get; } = new(Array.Empty<EditorAssetPostprocessorEntry>());

    public IReadOnlyList<Type> Types => _postprocessors.Select(entry => entry.PostprocessorType).ToArray();

    /// <summary>Run every postprocessor with the changes the native editor sent; returns the failures.</summary>
    public IReadOnlyList<string> Run(string changesJson)
    {
        using var document = JsonDocument.Parse(changesJson);
        return Postprocess(AssetChangesJson.Changes(document.RootElement));
    }

    /// <summary>
    /// Run each <see cref="AssetPostprocessor.OnPostprocessAllAssets"/> in
    /// order. One that throws does not stop the rest; the result lists the
    /// failures.
    /// </summary>
    public IReadOnlyList<string> Postprocess(AssetChanges changes)
    {
        var failures = new List<string>();
        foreach (var entry in _postprocessors)
        {
            try
            {
                entry.Create().OnPostprocessAllAssets(changes);
            }
            catch (Exception error)
            {
                failures.Add($"Asset postprocessor {entry.PostprocessorType.FullName} failed: {error.Message}");
            }
        }

        return failures;
    }
}
