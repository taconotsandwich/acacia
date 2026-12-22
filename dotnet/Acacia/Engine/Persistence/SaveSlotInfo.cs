namespace Acacia.Engine.Persistence;

/// <summary>Summary metadata for one occupied save slot.</summary>
public readonly struct SaveSlotInfo
{
    internal SaveSlotInfo(
        string name,
        int dataVersion,
        DateTime timestamp,
        float? playtimeSeconds,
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
    public string Name { get; init; }

    /// <summary>The data version the game wrote the save at.</summary>
    public int DataVersion { get; init; }

    public DateTime Timestamp { get; init; }
    public float? PlaytimeSeconds { get; init; }

    /// <summary>The preview image stored in the slot.</summary>
    public SaveThumbnail? Thumbnail { get; init; }

    public IReadOnlyDictionary<string, string> CustomMetadata { get; init; }
}
