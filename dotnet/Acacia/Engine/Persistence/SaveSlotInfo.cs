namespace Acacia.Engine.Persistence;

/// <summary>Summary metadata for one occupied save slot. Only the store builds one.</summary>
public sealed class SaveSlotInfo
{
    internal SaveSlotInfo(
        string name,
        int dataVersion,
        DateTime timestamp,
        double? playtimeSeconds,
        SaveThumbnail? thumbnail,
        IReadOnlyDictionary<string, string> customMetadata
    )
    {
        Name = name;
        DataVersion = dataVersion;
        Timestamp = timestamp;
        PlaytimeSeconds = playtimeSeconds;
        Thumbnail = thumbnail;
        CustomMetadata = customMetadata;
    }

    /// <summary>The slot's name.</summary>
    public string Name { get; }

    /// <summary>The data version the game wrote the save at.</summary>
    public int DataVersion { get; }

    /// <summary>When the save was written, in UTC, to the second.</summary>
    public DateTime Timestamp { get; }

    /// <summary>The play time recorded with the save, in seconds.</summary>
    public double? PlaytimeSeconds { get; }

    /// <summary>The preview image stored in the slot.</summary>
    public SaveThumbnail? Thumbnail { get; }

    /// <summary>The metadata written with the save.</summary>
    public IReadOnlyDictionary<string, string> CustomMetadata { get; }
}
