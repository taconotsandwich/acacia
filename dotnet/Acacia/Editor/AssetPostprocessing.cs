using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>
/// What one import changed: the assets it imported or imported again, and
/// the ones no longer in the asset database. A removed asset has no path
/// any more, so both lists hold ids, sorted; <c>EditorAssets.GetPath</c>
/// gives an imported asset's path.
/// </summary>
public sealed record AssetChanges(IReadOnlyList<AssetId> Imported, IReadOnlyList<AssetId> Removed);

/// <summary>
/// Runs after the editor imported assets. The editor finds each subclass in
/// the loaded editor code by its base class and creates it with its
/// parameterless constructor for each import. Postprocessors run in
/// <c>[ExecutionOrder]</c> order, lowest first; equal ones in assembly
/// reference order, then by type full name.
/// </summary>
public abstract class AssetPostprocessor
{
    /// <summary>
    /// After an import, once its assets are in the asset database and before
    /// <c>EditorEvents.AssetsChanged</c> is raised. A throw is reported and the
    /// other postprocessors still run.
    /// </summary>
    public virtual void OnPostprocessAllAssets(AssetChanges changes)
    {
    }
}

/// <summary>An asset postprocessor the generated declaration table lists.</summary>
internal sealed record EditorAssetPostprocessorEntry(Type PostprocessorType, int Order, Func<AssetPostprocessor> Create);

/// <summary>
/// The <see cref="AssetPostprocessor"/> subclasses of the loaded editor code,
/// in the order they run: <c>[ExecutionOrder]</c>, then the order the
/// generated tables list them in.
/// </summary>
internal sealed class ManagedAssetPostprocessors
{
    private readonly EditorAssetPostprocessorEntry[] postprocessors;

    public ManagedAssetPostprocessors(IEnumerable<EditorAssetPostprocessorEntry> entries)
    {
        postprocessors = entries.OrderBy(entry => entry.Order).ToArray();
    }

    public static ManagedAssetPostprocessors Empty { get; } = new(Array.Empty<EditorAssetPostprocessorEntry>());

    public IReadOnlyList<Type> Types => postprocessors.Select(entry => entry.PostprocessorType).ToArray();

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
        foreach (var entry in postprocessors)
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

/// <summary>The changes of an import as the native editor sends them: two arrays of asset ids.</summary>
internal static class AssetChangesJson
{
    public static AssetChanges Changes(JsonElement changes) =>
        new(Ids(changes.GetProperty("imported")), Ids(changes.GetProperty("removed")));

    private static IReadOnlyList<AssetId> Ids(JsonElement array) =>
        array.EnumerateArray().Select(id => AssetId.Parse(id.GetString() ?? string.Empty)).ToArray();
}
