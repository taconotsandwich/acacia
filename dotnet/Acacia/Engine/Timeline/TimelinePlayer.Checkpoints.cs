using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

public partial class TimelinePlayer
{
    private bool _ticking;
    private bool _destroyed;

    internal IEnumerable<TimelinePlayer> CheckpointChildren()
    {
        RequireCheckpointBoundary();
        foreach (var track in Timeline!.Tracks)
        foreach (var clip in track.Clips)
        {
            TimelineBindingId? binding = clip switch
            {
                TimelineNestedTimelineClip nested => nested.TimelineBindingId,
                TimelineControlClip
                {
                    Mode: TimelineControlMode.DriveNestedTimeline or TimelineControlMode.DriveTimeControl
                } control => control.ControlledBindingId,
                TimelinePlayableClip playable => playable.PlayableBindingId,
                _ => null,
            };
            if (binding is not { } id)
                continue;
            if (!Bindings!.TryGetTimeControl(id, out var target) || target is not TimelinePlayer child)
                throw new NotSupportedException(
                    $"Checkpoint binding '{id}' must target a TimelinePlayer, not an arbitrary time control."
                );
            yield return child;
        }
    }

    private void RequireCheckpointBoundary()
    {
        if (_ticking || _destroyed || _replay is not null || Timeline is null || Bindings is null)
            throw new InvalidOperationException("Checkpoint requires an assigned, live timeline between ticks.");
        if (
            _authoredSource is { } source
            && (!source.Handle.IsLoaded || !ReferenceEquals(source.Handle.Asset.Timeline, Timeline))
        )
            throw new InvalidOperationException("Authored timeline revision changed or is unavailable.");
    }

    internal CheckpointState CaptureTimelineState()
    {
        RequireCheckpointBoundary();
        if (
            !float.IsFinite(_currentTime)
            || !float.IsFinite(_previousTime)
            || !float.IsFinite(_speed)
            || !float.IsFinite(_weight)
            || !float.IsFinite(_initialTime)
        )
            throw new InvalidOperationException("Cannot checkpoint non-finite playback state.");
        EnumGuards.ThrowIfUndefined(_loopMode, nameof(LoopMode));
        return new CheckpointState(this);
    }

    internal sealed class CheckpointState
    {
        internal TimelinePlayer Player => _player;
        private readonly TimelinePlayer _player;
        private readonly TimelineDefinition _timeline;
        private readonly TimelineBindingSet _bindings;
        private readonly ulong _bindingRevision;
        private readonly ITrackBinder?[] _binders;
        private readonly ITimelineTrackCheckpoint[] _tracks;
        private readonly ClipStamp[][] _clips;
        private readonly bool[] _muted,
            _observedMuted;
        private readonly long[] _entered,
            _methods;
        private readonly int[] _markers;
        private readonly TimelineBlendCoordinator.BlendKey[] _owned;
        private readonly float _time,
            _previous,
            _speed,
            _weight,
            _initial;
        private readonly LoopMode _wrap;
        private readonly TimelinePlaybackState _state;
        private readonly PlaybackResult _result;
        private readonly int _direction;
        private readonly bool _reconcile;

        internal CheckpointState(TimelinePlayer player)
        {
            _player = player;
            _timeline = player.Timeline!;
            _bindings = player.Bindings!;
            _bindingRevision = _bindings.Revision;
            _binders = player._binders;
            _tracks = new ITimelineTrackCheckpoint[_timeline.Tracks.Count];
            _clips = new ClipStamp[_tracks.Length][];
            _muted = new bool[_tracks.Length];
            for (int i = 0; i < _tracks.Length; i++)
            {
                var track = _timeline.Tracks[i];
                if (_binders[i] is not ITimelineCheckpointBinder binder)
                    throw new NotSupportedException($"Track '{track.Name}' has no checkpoint contract.");
                _tracks[i] = binder.CaptureCheckpoint(player.CreateEvaluationContext(track, player._currentTime))
                    ?? throw new InvalidOperationException("Binder returned no checkpoint.");
                _clips[i] = track.Clips.Select(ClipStamp.Capture).ToArray();
                _muted[i] = track.Muted;
            }
            _observedMuted = (bool[])player._trackMuted.Clone();
            _entered = player._enteredClips.ToArray();
            _methods = player._firedMethodCallClips.ToArray();
            _markers = player._firedMarkers.ToArray();
            _owned = player._ownedProperties.ToArray();
            _time = player._currentTime;
            _previous = player._previousTime;
            _speed = player._speed;
            _weight = player._weight;
            _initial = player._initialTime;
            _wrap = player._loopMode;
            _state = player.State;
            _result = player.Result;
            _direction = player._direction;
            _reconcile = player._reconcilePending;
        }

        internal void Validate()
        {
            _player.RequireCheckpointBoundary();
            if (
                !ReferenceEquals(_player.Timeline, _timeline)
                || !ReferenceEquals(_player.Bindings, _bindings)
                || _bindings.Revision != _bindingRevision
                || !ReferenceEquals(_player._binders, _binders)
            )
                throw new InvalidOperationException("Timeline assignment or bindings changed since capture.");
            for (int i = 0; i < _tracks.Length; i++)
            {
                var track = _timeline.Tracks[i];
                if (track.Muted != _muted[i] || !track.Clips.Select(ClipStamp.Capture).SequenceEqual(_clips[i]))
                    throw new InvalidOperationException($"Timeline track '{track.Name}' changed since capture.");
                _tracks[i].Validate(_player.CreateEvaluationContext(track, _time));
            }
        }

        internal void Restore(ref CallbackFailures failures)
        {
            var player = _player;
            player._currentTime = _time;
            player._previousTime = _previous;
            player._speed = _speed;
            player._weight = _weight;
            player._initialTime = _initial;
            player._loopMode = _wrap;
            player.State = _state;
            player.Result = _result;
            player._direction = _direction;
            player._reconcilePending = _reconcile;
            player._trackMuted = (bool[])_observedMuted.Clone();
            Replace(player._enteredClips, _entered);
            Replace(player._firedMethodCallClips, _methods);
            Replace(player._firedMarkers, _markers);
            Replace(player._ownedProperties, _owned);
            player._claimedProperties.Clear();
            for (int i = 0; i < _tracks.Length; i++)
            {
                try
                {
                    _tracks[i].Restore(player.CreateEvaluationContext(_timeline.Tracks[i], _time));
                }
                catch (Exception exception)
                {
                    failures.Add(exception);
                }
            }
        }

        private static void Replace<T>(HashSet<T> target, T[] values)
        {
            target.Clear();
            target.UnionWith(values);
        }
    }

    private readonly record struct ClipStamp(
        TimelineClip Clip,
        float Speed,
        Ease BlendIn,
        float InSeconds,
        Ease BlendOut,
        float OutSeconds,
        CurveExtrapolation? Pre,
        CurveExtrapolation? Post,
        bool Active,
        float Fade
    )
    {
        internal static ClipStamp Capture(TimelineClip clip) =>
            new(
                clip,
                clip.SpeedMultiplier,
                clip.BlendInCurve,
                clip.BlendInDuration,
                clip.BlendOutCurve,
                clip.BlendOutDuration,
                clip.PreExtrapolation,
                clip.PostExtrapolation,
                clip is TimelineActivationClip activation && activation.ActiveWhenInClip,
                clip is TimelineAudioClip audio ? audio.FadeOutSeconds : 0f
            );
    }
}
