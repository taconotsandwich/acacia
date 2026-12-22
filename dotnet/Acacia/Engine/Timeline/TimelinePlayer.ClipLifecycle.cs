namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer : IOnDisable, IOnDestroy
{
    // Clips entered and not exited yet, keyed like _firedMethodCallClips.
    private readonly HashSet<long> _enteredClips = new();

    // Set when the head jumps outside travel (Play from Stopped, Seek, a new timeline, OnDisable):
    // the next Tick brings the entered set in line with the clips at the head before it advances.
    private bool _reconcilePending;
    private bool[] _trackMuted = Array.Empty<bool>();

    /// <summary>The clips entered and not exited yet, in track then clip order.</summary>
    internal IReadOnlyList<TimelineClip> EnteredClips
    {
        get
        {
            var entered = new List<TimelineClip>();
            if (Timeline is not { } timeline)
                return entered;
            for (int trackIndex = 0; trackIndex < timeline.Tracks.Count; trackIndex++)
            {
                var clips = timeline.Tracks[trackIndex].Clips;
                for (int clipIndex = 0; clipIndex < clips.Count; clipIndex++)
                {
                    if (_enteredClips.Contains(ClipKey(trackIndex, clipIndex)))
                        entered.Add(clips[clipIndex]);
                }
            }
            return entered;
        }
    }

    /// <summary>
    /// Implements <see cref="IOnDisable"/>. Exits every entered clip and releases every property it
    /// drives, keeping the playback state, so a playing player that is enabled again re-enters the
    /// clips at its head on its next update.
    /// </summary>
    void IOnDisable.OnDisable()
    {
        var failures = new CallbackFailures();
        ExitAllClips(ref failures);
        ReleaseAllProperties(ref failures);
        _reconcilePending = true;
        failures.ThrowIfAny();
    }

    /// <summary>
    /// Implements <see cref="IOnDestroy"/>. Exits every entered clip and releases every property it
    /// drives, then releases the assets the binders hold.
    /// </summary>
    void IOnDestroy.OnDestroy()
    {
        _destroyed = true;
        var failures = new CallbackFailures();
        ExitAllClips(ref failures);
        ReleaseAllProperties(ref failures);
        ReleaseBinderAssets();
        ReleaseAuthoredSource();
        failures.ThrowIfAny();
    }

    private static long ClipKey(int trackIndex, int clipIndex) => ((long)trackIndex << 32) | (uint)clipIndex;

    // Zero-duration clips are never active: they are method calls with their own fired set.
    private static bool IsActive(TimelineTrack track, TimelineClip clip, float time) =>
        !track.Muted && clip.StartTime <= time && time < clip.EndTime;

    /// <summary>
    /// Before the first travel after a jump, reconcile at <paramref name="start"/>. Loop and
    /// PingPong fold a head outside the timeline back into it, which is a jump too.
    /// </summary>
    private void BeginTravel(float start, ref CallbackFailures failures)
    {
        if (_reconcilePending || start != _currentTime)
        {
            _reconcilePending = false;
            ReconcileEnteredClips(start, ref failures);
        }
        else
            ReconcileMutedTracks(start, ref failures);
    }

    private void ReconcileMutedTracks(float time, ref CallbackFailures failures)
    {
        if (Timeline is not { } timeline)
            return;
        // Only reconcile changed tracks: reconciling every clip would undo the directional
        // enter/exit semantics when reverse travel lands exactly on a clip boundary.
        for (int index = 0; index < timeline.Tracks.Count; index++)
        {
            var track = timeline.Tracks[index];
            if (!track.Muted || _trackMuted[index])
                continue;
            _trackMuted[index] = true;
            for (int clip = 0; clip < track.Clips.Count; clip++)
                ExitClip(index, clip, time, ref failures);
        }
        for (int index = 0; index < timeline.Tracks.Count; index++)
        {
            var track = timeline.Tracks[index];
            if (track.Muted || !_trackMuted[index])
                continue;
            _trackMuted[index] = false;
            for (int clip = 0; clip < track.Clips.Count; clip++)
                if (IsActive(track, track.Clips[clip], time))
                    EnterClip(index, clip, time, ref failures);
        }
    }

    /// <summary>
    /// Bring the entered set in line with the clips active at <paramref name="time"/> after a jump:
    /// exit the entered clips that are not active, then enter the active clips that are not entered.
    /// The clips the jump skipped get no events.
    /// </summary>
    private void ReconcileEnteredClips(float time, ref CallbackFailures failures)
    {
        if (Timeline is not { } timeline)
            return;
        for (int trackIndex = 0; trackIndex < timeline.Tracks.Count; trackIndex++)
        {
            var track = timeline.Tracks[trackIndex];
            _trackMuted[trackIndex] = track.Muted;
            for (int clipIndex = 0; clipIndex < track.Clips.Count; clipIndex++)
            {
                if (!IsActive(track, track.Clips[clipIndex], time))
                    ExitClip(trackIndex, clipIndex, time, ref failures);
            }
        }
        for (int trackIndex = 0; trackIndex < timeline.Tracks.Count; trackIndex++)
        {
            var track = timeline.Tracks[trackIndex];
            for (int clipIndex = 0; clipIndex < track.Clips.Count; clipIndex++)
            {
                if (IsActive(track, track.Clips[clipIndex], time))
                    EnterClip(trackIndex, clipIndex, time, ref failures);
            }
        }
    }

    /// <summary>
    /// Fire the clip enters and exits of continuous travel from <paramref name="from"/> to
    /// <paramref name="to"/>, in travel order. Forward, a clip enters at its start and exits at its
    /// end; backward, it enters below its end and exits below its start. At equal times exits fire
    /// before enters, then events go in track and clip order.
    /// </summary>
    private void ProcessClipCrossings(float from, float to, ref CallbackFailures failures)
    {
        if (Timeline is not { } timeline || from == to)
            return;
        bool forward = to > from;
        float low = forward ? from : to;
        float high = forward ? to : from;
        List<ClipEvent>? events = null;
        for (int trackIndex = 0; trackIndex < timeline.Tracks.Count; trackIndex++)
        {
            var track = timeline.Tracks[trackIndex];
            for (int clipIndex = 0; clipIndex < track.Clips.Count; clipIndex++)
            {
                var clip = track.Clips[clipIndex];
                if (clip.EndTime <= clip.StartTime)
                    continue;
                float enterAt = forward ? clip.StartTime : clip.EndTime;
                float exitAt = forward ? clip.EndTime : clip.StartTime;
                // Exits ignore Muted, so a clip entered before its track was muted still exits.
                if (!track.Muted && low < enterAt && enterAt <= high)
                    (events ??= new()).Add(
                        new ClipEvent(forward ? enterAt : -enterAt, Exit: false, trackIndex, clipIndex)
                    );
                if (low < exitAt && exitAt <= high)
                    (events ??= new()).Add(
                        new ClipEvent(forward ? exitAt : -exitAt, Exit: true, trackIndex, clipIndex)
                    );
            }
        }
        if (events is null)
            return;

        events.Sort(CompareClipEvents);
        foreach (var clipEvent in events)
        {
            if (clipEvent.Exit)
                ExitClip(clipEvent.TrackIndex, clipEvent.ClipIndex, to, ref failures);
            else
                EnterClip(clipEvent.TrackIndex, clipEvent.ClipIndex, to, ref failures);
        }
    }

    /// <summary>Exit every entered clip, in track then clip order.</summary>
    private void ExitAllClips(ref CallbackFailures failures)
    {
        if (_enteredClips.Count == 0)
            return;
        if (Timeline is { } timeline)
        {
            for (int trackIndex = 0; trackIndex < timeline.Tracks.Count; trackIndex++)
            {
                for (int clipIndex = 0; clipIndex < timeline.Tracks[trackIndex].Clips.Count; clipIndex++)
                    ExitClip(trackIndex, clipIndex, _currentTime, ref failures);
            }
        }
        _enteredClips.Clear();
    }

    // An enter that throws still counts as entered, so the exit can undo its partial work.
    private void EnterClip(int trackIndex, int clipIndex, float time, ref CallbackFailures failures)
    {
        if (!_enteredClips.Add(ClipKey(trackIndex, clipIndex)))
            return;
        try
        {
            DispatchClipEvent(trackIndex, clipIndex, exit: false, time);
        }
        catch (Exception exception)
        {
            failures.Add(exception);
        }
    }

    private void ExitClip(int trackIndex, int clipIndex, float time, ref CallbackFailures failures)
    {
        if (!_enteredClips.Remove(ClipKey(trackIndex, clipIndex)))
            return;
        try
        {
            DispatchClipEvent(trackIndex, clipIndex, exit: true, time);
        }
        catch (Exception exception)
        {
            failures.Add(exception);
        }
    }

    private void DispatchClipEvent(int trackIndex, int clipIndex, bool exit, float time)
    {
        var track = Timeline!.Tracks[trackIndex];
        var clip = track.Clips[clipIndex];
        var binder = RequireBinder(trackIndex, track);
        if (binder is ITimelineContextTrackBinder contextBinder)
        {
            var context = CreateEvaluationContext(track, time);
            if (exit)
                contextBinder.OnClipExit(context, clip);
            else
                contextBinder.OnClipEnter(context, clip);
            return;
        }

        var entity = ResolveRequiredTargetEntity(track);
        if (exit)
            binder.OnClipExit(entity, clip);
        else
            binder.OnClipEnter(entity, clip);
    }

    // Order is the event time, negated for backward travel, so ascending order is travel order.
    private readonly record struct ClipEvent(float Order, bool Exit, int TrackIndex, int ClipIndex);

    private static int CompareClipEvents(ClipEvent a, ClipEvent b)
    {
        int order = a.Order.CompareTo(b.Order);
        if (order == 0)
            order = b.Exit.CompareTo(a.Exit);
        if (order == 0)
            order = a.TrackIndex.CompareTo(b.TrackIndex);
        return order != 0 ? order : a.ClipIndex.CompareTo(b.ClipIndex);
    }
}
