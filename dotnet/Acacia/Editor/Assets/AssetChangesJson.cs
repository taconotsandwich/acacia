using System.Text.Json;
using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>Typed changes sent by the native editor.</summary>
internal static class AssetChangesJson
{
    public static AssetChanges Changes(JsonElement changes) => new(changes.EnumerateArray().Select(Change).ToArray());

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
            oldPath
        );
    }
}
