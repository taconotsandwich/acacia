namespace Acacia.Engine.Persistence;

public readonly struct SaveSlotInfo
{
    internal SaveSlotInfo(
        int slotIndex,
        DateTime timestamp,
        int schemaVersion,
        float? playtimeSeconds,
        string? thumbnailPath,
        IReadOnlyDictionary<string, string> customMetadata
    )
    {
        SlotIndex = slotIndex;
        Timestamp = timestamp;
        SchemaVersion = schemaVersion;
        PlaytimeSeconds = playtimeSeconds;
        ThumbnailPath = thumbnailPath;
        CustomMetadata = customMetadata;
    }

    public int SlotIndex { get; init; }
    public DateTime Timestamp { get; init; }
    public int SchemaVersion { get; init; }
    public float? PlaytimeSeconds { get; init; }
    public string? ThumbnailPath { get; init; }
    public IReadOnlyDictionary<string, string> CustomMetadata { get; init; }
}
