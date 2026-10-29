using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Assets;

public enum AssetChangeKind
{
    Imported,
    Moved,
    Deleted,
}

public sealed record AssetChangeEvent(
    AssetChangeKind Kind,
    AssetId Asset,
    string Path,
    string? OldPath);

/// <summary>
/// Imported, deleted and moved assets, including paths retained before removal
/// and the previous path of each move.
/// </summary>
public sealed record AssetChanges(IReadOnlyList<AssetChangeEvent> Changes);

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

/// <summary>Typed changes sent by the native editor.</summary>
internal static class AssetChangesJson
{
    public static AssetChanges Changes(JsonElement changes) =>
        new(changes.EnumerateArray().Select(Change).ToArray());

    private static AssetChangeEvent Change(JsonElement change)
    {
        var kind = change.GetProperty("kind").GetString() switch
        {
            "imported" => AssetChangeKind.Imported,
            "moved" => AssetChangeKind.Moved,
            "deleted" => AssetChangeKind.Deleted,
            var other => throw new ArgumentException($"Unknown asset change kind '{other}'."),
        };
        var oldPath = change.GetProperty("oldPath").GetString();
        if (kind == AssetChangeKind.Moved && string.IsNullOrEmpty(oldPath))
            throw new ArgumentException("A moved asset must include its previous path.");
        return new AssetChangeEvent(
            kind,
            AssetId.Parse(change.GetProperty("asset").GetString() ?? string.Empty),
            change.GetProperty("path").GetString() ?? string.Empty,
            oldPath);
    }
}
