using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Editor-only grouping of tracks for organization in the timeline panel. Carries no runtime
/// behavior: groups do not affect evaluation, blending, or marker dispatch.
/// </summary>
/// <remarks>
/// Spec: the design notes section 9.4.
/// </remarks>
public sealed class TrackGroup
{
    private readonly TimelineTrackId[] _trackIds;

    /// <summary>Construct a group with a stable id, display name, and member track ids.</summary>
    public TrackGroup(TimelineGroupId id, string name, IEnumerable<TimelineTrackId> trackIds)
    {
        ArgumentException.ThrowIfNullOrEmpty(name);
        ArgumentNullException.ThrowIfNull(trackIds);

        Id = id;
        Name = name;
        _trackIds = trackIds.ToArray();
        TrackIds = new ReadOnlyCollection<TimelineTrackId>(_trackIds);
    }

    /// <summary>Stable authored group id.</summary>
    public TimelineGroupId Id { get; }

    /// <summary>Display name shown in the editor.</summary>
    public string Name { get; }

    /// <summary>Stable ids of tracks contained by this group.</summary>
    public IReadOnlyList<TimelineTrackId> TrackIds { get; }
}
