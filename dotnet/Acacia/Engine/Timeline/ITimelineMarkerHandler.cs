namespace Acacia.Engine.Timeline;

/// <summary>Optional runtime handler for custom marker types.</summary>
public interface ITimelineMarkerHandler
{
    void OnMarker(TimelineMarkerEvent marker);
}
