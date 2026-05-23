using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A complete timeline: an ordered set of tracks, signals, and editor groupings, plus a
/// total duration that bounds playback. Conceptually a pure function of time.
/// </summary>
/// <remarks>
/// <para>
/// Timelines are stored inline in node TOML under <c>[node.components.TimelinePlayer.timeline]</c>
/// (spec section 10). At load time the TOML parser constructs the asset graph; sampling code
/// then treats it as immutable input.
/// </para>
/// <para>
/// Spec: the design notes section 9.2.
/// </para>
/// </remarks>
public sealed class TimelineAsset
{
    private readonly TimelineTrack[] _tracks;
    private readonly TimelineSignal[] _signals;
    private readonly TrackGroup[] _groups;

    /// <summary>Construct an asset from its tracks, signals, and groups.</summary>
    public TimelineAsset(
        float duration,
        IEnumerable<TimelineTrack> tracks,
        IEnumerable<TimelineSignal>? signals = null,
        IEnumerable<TrackGroup>? groups = null)
    {
        if (float.IsNaN(duration) || float.IsInfinity(duration) || duration < 0f)
            throw new ArgumentException("Duration must be finite and non-negative.", nameof(duration));
        ArgumentNullException.ThrowIfNull(tracks);

        Duration = duration;
        _tracks = tracks.ToArray();
        _signals = (signals ?? Array.Empty<TimelineSignal>()).OrderBy(static s => s.Time).ToArray();
        _groups = (groups ?? Array.Empty<TrackGroup>()).ToArray();

        Tracks = new ReadOnlyCollection<TimelineTrack>(_tracks);
        Signals = new ReadOnlyCollection<TimelineSignal>(_signals);
        Groups = new ReadOnlyCollection<TrackGroup>(_groups);
    }

    /// <summary>Total length of the timeline in seconds. Bounds wrap and clamp behavior.</summary>
    public float Duration { get; }

    /// <summary>Tracks evaluated each frame, in declared order.</summary>
    public IReadOnlyList<TimelineTrack> Tracks { get; }

    /// <summary>Signal markers, sorted by <see cref="TimelineSignal.Time"/> ascending.</summary>
    public IReadOnlyList<TimelineSignal> Signals { get; }

    /// <summary>Editor-only track groupings; have no runtime effect on evaluation.</summary>
    public IReadOnlyList<TrackGroup> Groups { get; }
}
