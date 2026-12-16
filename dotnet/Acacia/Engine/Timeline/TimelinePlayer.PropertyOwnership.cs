using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    // The properties this player drives, and those it claimed in the current tick.
    private HashSet<TimelineBlendCoordinator.BlendKey> _ownedProperties = new();
    private HashSet<TimelineBlendCoordinator.BlendKey> _claimedProperties = new();

    /// <summary>
    /// Claim the property <paramref name="binder"/> writes on <paramref name="entity"/> before
    /// posting a value of <paramref name="weight"/> to it. False when there is nothing to post: a
    /// weight of zero or less, or a value type the property does not hold.
    /// </summary>
    internal bool ClaimProperty<T>(EntityRef entity, ITrackBinder<T> binder, float weight)
    {
        if (weight <= 0f || !TimelineBlendCoordinator.Claim(this, entity, binder, out var key))
            return false;
        _claimedProperties.Add(key);
        _ownedProperties.Add(key);
        return true;
    }

    private void HoldEndingProperties(float time, ref CallbackFailures failures)
    {
        if (Timeline is not { } timeline || Weight <= 0f || _ownedProperties.Count == 0)
            return;
        for (int index = 0; index < timeline.Tracks.Count; index++)
        {
            var track = timeline.Tracks[index];
            // Clip ranges are half-open. Preserve the last sample of an ending clip without
            // sampling it again, but do not retain a clip that ended earlier in this tick.
            if (track.Muted || !track.Clips.Any(clip => clip.StartTime < time && clip.EndTime == time))
                continue;
            try
            {
                var binder = RequireBinder(index, track);
                if (binder is ITimelineContextTrackBinder)
                    continue;
                var entity = ResolveRequiredTargetEntity(track);
                var key = new TimelineBlendCoordinator.BlendKey(entity.Inner.Bits, binder.PropertyPath);
                if (_ownedProperties.Contains(key))
                    _claimedProperties.Add(key);
            }
            catch (Exception exception)
            {
                failures.Add(exception);
            }
        }
    }

    /// <summary>
    /// At the end of a tick, release the properties this player drove and did not claim in the
    /// tick: its clip ended with no extrapolation, the head jumped, or its weight fell to zero.
    /// </summary>
    private void ReleaseUnclaimedProperties(ref CallbackFailures failures)
    {
        List<TimelineBlendCoordinator.BlendKey>? released = null;
        foreach (var key in _ownedProperties)
        {
            if (!_claimedProperties.Contains(key))
                (released ??= new()).Add(key);
        }
        (_ownedProperties, _claimedProperties) = (_claimedProperties, _ownedProperties);
        _claimedProperties.Clear();
        if (released is null)
            return;
        foreach (var key in released)
            TimelineBlendCoordinator.Release(this, key, ref failures);
    }

    /// <summary>Release every property this player drives. The ones no other player drives are restored.</summary>
    private void ReleaseAllProperties(ref CallbackFailures failures)
    {
        _claimedProperties.Clear();
        if (_ownedProperties.Count == 0)
            return;
        var released = _ownedProperties.ToArray();
        _ownedProperties.Clear();
        foreach (var key in released)
            TimelineBlendCoordinator.Release(this, key, ref failures);
    }
}
