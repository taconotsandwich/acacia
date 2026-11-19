using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A complete timeline: an ordered set of tracks, markers, and editor groupings, plus a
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
public sealed class TimelineDefinition
{
    private readonly TimelineTrack[] _tracks;
    private readonly TimelineMarker[] _markers;
    private readonly TrackGroup[] _groups;
    private readonly TimelineBindingSlot[] _bindings;

    public const string V1Schema = "acacia.timeline.v1";

    /// <summary>Construct an asset from its tracks, markers, and groups.</summary>
    public TimelineDefinition(
        string schema,
        float duration,
        IEnumerable<TimelineBindingSlot> bindings,
        IEnumerable<TimelineTrack> tracks,
        IEnumerable<TimelineMarker>? markers = null,
        IEnumerable<TrackGroup>? groups = null)
    {
        if (!string.Equals(schema, V1Schema, StringComparison.Ordinal))
            throw new ArgumentException($"Timeline schema must be '{V1Schema}'.", nameof(schema));
        if (float.IsNaN(duration) || float.IsInfinity(duration) || duration < 0f)
            throw new ArgumentException("Duration must be finite and non-negative.", nameof(duration));
        ArgumentNullException.ThrowIfNull(bindings);
        ArgumentNullException.ThrowIfNull(tracks);

        Schema = schema;
        Duration = duration;
        _bindings = bindings.ToArray();
        _tracks = tracks.ToArray();
        _markers = (markers ?? Array.Empty<TimelineMarker>()).OrderBy(static m => m.Time).ToArray();
        _groups = (groups ?? Array.Empty<TrackGroup>()).ToArray();

        Bindings = new ReadOnlyCollection<TimelineBindingSlot>(_bindings);
        Tracks = new ReadOnlyCollection<TimelineTrack>(_tracks);
        Markers = new ReadOnlyCollection<TimelineMarker>(_markers);
        Groups = new ReadOnlyCollection<TrackGroup>(_groups);
    }

    /// <summary>Serialized timeline schema id. v1 assets must be <c>acacia.timeline.v1</c>.</summary>
    public string Schema { get; }

    /// <summary>Total length of the timeline in seconds. Bounds wrap and clamp behavior.</summary>
    public float Duration { get; }

    /// <summary>Declared runtime binding slots for this reusable timeline asset.</summary>
    public IReadOnlyList<TimelineBindingSlot> Bindings { get; }

    /// <summary>Tracks evaluated each frame, in declared order.</summary>
    public IReadOnlyList<TimelineTrack> Tracks { get; }

    /// <summary>Markers sorted by <see cref="TimelineMarker.Time"/> ascending.</summary>
    public IReadOnlyList<TimelineMarker> Markers { get; }

    /// <summary>Editor-only track groupings; have no runtime effect on evaluation.</summary>
    public IReadOnlyList<TrackGroup> Groups { get; }
}
