using System.Globalization;

namespace Acacia.Engine.Persistence;

public sealed class SaveMetadata : Dictionary<string, string>
{
    public float? PlaytimeSeconds { get; set; }
    public string? ThumbnailPath { get; set; }

    internal IReadOnlyDictionary<string, string> ToNativeDictionary()
    {
        var metadata = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var pair in this)
        {
            RuntimeReferenceGuards.RequireName(pair.Key, nameof(pair.Key));
            ArgumentNullException.ThrowIfNull(pair.Value);
            metadata[pair.Key] = pair.Value;
        }
        if (PlaytimeSeconds.HasValue)
        {
            RuntimeReferenceGuards.RequireNonNegative(PlaytimeSeconds.Value, nameof(PlaytimeSeconds));
            metadata["playtime_seconds"] = PlaytimeSeconds.Value.ToString(
                CultureInfo.InvariantCulture);
        }
        if (ThumbnailPath is not null)
        {
            RuntimeReferenceGuards.RequireName(ThumbnailPath, nameof(ThumbnailPath));
            metadata["thumbnail_path"] = ThumbnailPath;
        }
        return metadata;
    }
}
