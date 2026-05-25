using System.Globalization;

namespace Acacia.Engine.Persistence;

public sealed class SaveMetadata : Dictionary<string, string>
{
    public float? PlaytimeSeconds { get; set; }
    public string? ThumbnailPath { get; set; }

    internal IReadOnlyDictionary<string, string> ToNativeDictionary()
    {
        var metadata = new Dictionary<string, string>(this, StringComparer.Ordinal);
        if (PlaytimeSeconds.HasValue)
        {
            metadata["playtime_seconds"] = PlaytimeSeconds.Value.ToString(
                CultureInfo.InvariantCulture);
        }
        if (!string.IsNullOrEmpty(ThumbnailPath))
            metadata["thumbnail_path"] = ThumbnailPath;
        return metadata;
    }
}
