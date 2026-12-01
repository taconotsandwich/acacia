using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A typed marker at a specific time on a timeline. Markers are sorted globally on the asset
/// and fire when playback crosses their time going forward.
/// </summary>
public sealed class TimelineMarker
{
    private readonly Dictionary<string, string> _payload;
    private readonly ReadOnlyDictionary<string, string> _payloadView;

    /// <summary>Construct a marker with a stable id, registered type id, time, and payload.</summary>
    public TimelineMarker(
        TimelineMarkerId id,
        MarkerTypeId typeId,
        float time,
        TimelineBindingId? bindingId = null,
        IReadOnlyDictionary<string, string>? payload = null)
    {
        if (typeId.IsUnbound)
            throw new ArgumentException("Marker type id must be bound.", nameof(typeId));
        if (float.IsNaN(time) || float.IsInfinity(time))
            throw new ArgumentException("Marker time must be finite.", nameof(time));

        Id = id;
        TypeId = typeId;
        Time = time;
        BindingId = bindingId;
        _payload = payload is null
            ? new Dictionary<string, string>(StringComparer.Ordinal)
            : new Dictionary<string, string>(payload, StringComparer.Ordinal);
        _payloadView = new ReadOnlyDictionary<string, string>(_payload);
    }

    /// <summary>Stable authored marker id used by subscribers and diagnostics.</summary>
    public TimelineMarkerId Id { get; }

    /// <summary>Registered marker type id.</summary>
    public MarkerTypeId TypeId { get; }

    /// <summary>Time in seconds relative to the timeline's zero.</summary>
    public float Time { get; }

    /// <summary>Optional binding slot this marker addresses.</summary>
    public TimelineBindingId? BindingId { get; }

    /// <summary>Marker payload. v1 payload values are strings to keep TOML and API shape deterministic.</summary>
    public IReadOnlyDictionary<string, string> Payload => _payloadView;
}

/// <summary>Event emitted when a timeline finishes finite playback.</summary>
public readonly record struct TimelineFinishedEvent(Node? Entity, AssetId Timeline);

/// <summary>Marker event emitted by <see cref="TimelinePlayer"/>.</summary>
public readonly record struct TimelineMarkerEvent(
    TimelineMarkerId Id,
    MarkerTypeId TypeId,
    TimelineBindingId? BindingId,
    IReadOnlyDictionary<string, string> Payload);

/// <summary>Optional runtime handler for custom marker types.</summary>
public interface ITimelineMarkerHandler
{
    void OnMarker(TimelineMarkerEvent marker);
}
