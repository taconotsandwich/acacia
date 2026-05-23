using System.Collections.ObjectModel;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Editor-only grouping of tracks for organization in the timeline panel. Carries no runtime
/// behavior: groups do not affect evaluation, blending, or signal dispatch.
/// </summary>
/// <remarks>
/// Spec: the design notes section 9.4.
/// </remarks>
public sealed class TrackGroup
{
    private readonly int[] _trackIndices;

    /// <summary>Construct a group with a display name and the track indices it contains.</summary>
    public TrackGroup(string name, IEnumerable<int> trackIndices)
    {
        ArgumentException.ThrowIfNullOrEmpty(name);
        ArgumentNullException.ThrowIfNull(trackIndices);

        Name = name;
        _trackIndices = trackIndices.ToArray();
        TrackIndices = new ReadOnlyCollection<int>(_trackIndices);
    }

    /// <summary>Display name shown in the editor.</summary>
    public string Name { get; }

    /// <summary>Indices into the owning <see cref="TimelineAsset.Tracks"/>.</summary>
    public IReadOnlyList<int> TrackIndices { get; }
}
