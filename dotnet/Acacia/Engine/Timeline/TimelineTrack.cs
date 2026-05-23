using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// A named sequence of <see cref="TimelineClip"/>s targeting a single property or method on a
/// resolved entity. The binder is attached at load time once the track's
/// <see cref="TrackTypeId"/> has been looked up in the registry.
/// </summary>
/// <remarks>
/// Spec: the design notes section 9.3.
/// </remarks>
public sealed class TimelineTrack
{
    private readonly List<TimelineClip> _clips;

    /// <summary>
    /// Construct a track. The clip list is owned by the track and may be mutated by the
    /// editor; sampling code reads <see cref="Clips"/> as a read-only view.
    /// </summary>
    public TimelineTrack(
        string name,
        TrackTypeId typeId,
        string targetPath,
        IEnumerable<TimelineClip>? clips = null)
    {
        ArgumentException.ThrowIfNullOrEmpty(name);
        ArgumentNullException.ThrowIfNull(targetPath);

        Name = name;
        TypeId = typeId;
        TargetPath = targetPath;
        _clips = clips is null ? new List<TimelineClip>() : new List<TimelineClip>(clips);
        Clips = new ReadOnlyCollection<TimelineClip>(_clips);
    }

    /// <summary>Human-readable name; shown in the editor and used in diagnostics.</summary>
    public string Name { get; }

    /// <summary>Generated id identifying the track's binder kind.</summary>
    public TrackTypeId TypeId { get; }

    /// <summary>
    /// Relative path from the owning <c>TimelinePlayer</c>'s entity to the target node
    /// (<c>"."</c>, <c>"Child"</c>, <c>"Parent/Sibling"</c>; see spec section 10).
    /// </summary>
    public string TargetPath { get; }

    /// <summary>Clips on this track, ordered by their <see cref="TimelineClip.StartTime"/>.</summary>
    public IReadOnlyList<TimelineClip> Clips { get; }

    /// <summary>
    /// Resolved binder. Null until the registry has bound the track's <see cref="TypeId"/>;
    /// the sampler skips tracks whose binder remains unresolved.
    /// </summary>
    public ITrackBinder? Binder { get; internal set; }

    /// <summary>Editor-only mute toggle. Muted tracks are skipped during evaluation.</summary>
    public bool Muted { get; set; }

    /// <summary>Append a clip and keep <see cref="Clips"/> sorted by <c>StartTime</c>.</summary>
    public void AddClip(TimelineClip clip)
    {
        ArgumentNullException.ThrowIfNull(clip);
        int insert = 0;
        while (insert < _clips.Count && _clips[insert].StartTime <= clip.StartTime)
            insert++;
        _clips.Insert(insert, clip);
    }
}
