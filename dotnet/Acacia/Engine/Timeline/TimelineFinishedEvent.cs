namespace Acacia.Engine.Timeline;

/// <summary>Event emitted when a timeline finishes finite playback.</summary>
public readonly record struct TimelineFinishedEvent(Node? Entity, AssetRef<TimelineAsset> Timeline);
