using System.Globalization;

namespace Acacia.Engine.Persistence;

/// <summary>What a save keeps beside its data, for a save menu to show without reading it.</summary>
public sealed class SaveMetadata
{
    /// <summary>The game's own key and value pairs.</summary>
    public Dictionary<string, string> Custom { get; } = new(StringComparer.Ordinal);

    /// <summary>The play time in seconds, finite and not negative, stored under <c>playtime_seconds</c>.</summary>
    public double? PlaytimeSeconds { get; set; }

    /// <summary>The preview image stored in the slot.</summary>
    public SaveThumbnail? Thumbnail { get; set; }

    internal IReadOnlyDictionary<string, string> ToNativeDictionary()
    {
        var metadata = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var pair in Custom)
        {
            RuntimeReferenceGuards.RequireName(pair.Key, nameof(pair.Key));
            ArgumentNullException.ThrowIfNull(pair.Value);
            metadata[pair.Key] = pair.Value;
        }
        if (PlaytimeSeconds.HasValue)
        {
            RuntimeReferenceGuards.RequireNonNegative(PlaytimeSeconds.Value, nameof(PlaytimeSeconds));
            metadata["playtime_seconds"] = PlaytimeSeconds.Value.ToString(CultureInfo.InvariantCulture);
        }
        return metadata;
    }
}
