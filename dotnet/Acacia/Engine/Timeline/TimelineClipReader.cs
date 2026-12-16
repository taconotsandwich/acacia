namespace Acacia.Engine.Timeline;

/// <summary>Reads a typed custom timeline clip from the pre-deserialized timeline document.</summary>
internal delegate TClip TimelineClipReader<out TClip>(
    TimelineClipId id,
    float startTime,
    float duration,
    IReadOnlyDictionary<string, object?> trackEntry,
    IReadOnlyDictionary<string, object?> clipEntry
)
    where TClip : TimelineClip;
