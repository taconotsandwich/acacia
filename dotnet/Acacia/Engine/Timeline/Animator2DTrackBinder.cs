#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Binder for <see cref="TimelineAnimator2DTrackClip"/>, driving clip playback on an
/// <see cref="Animator2D"/> track while the timeline clip is active.
/// </summary>
internal sealed class Animator2DTrackBinder : ITrackBinder, ITimelineCheckpointBinder
{
    private readonly Func<Entity, TimelineAnimator2DTrackClip, PlaybackHandle> _play;
    private readonly Action<Entity, int, float> _seek;
    private readonly Action<Entity, PlaybackHandle, int, float> _stop;

    public Animator2DTrackBinder()
        : this(PlayOnAnimator, SeekOnAnimator, StopOnAnimator) { }

    internal Animator2DTrackBinder(
        Func<Entity, TimelineAnimator2DTrackClip, PlaybackHandle> play,
        Action<Entity, int, float> seek,
        Action<Entity, PlaybackHandle, int, float> stop
    )
    {
        _play = play;
        _seek = seek;
        _stop = stop;
    }

    internal Dictionary<TimelineClipId, (int Track, PlaybackHandle Handle, float FadeOut)> Active { get; } = new();

    public void OnClipEnter(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DTrackClip trackClip)
            throw new ArgumentException("Animator2DTrackBinder requires a TimelineAnimator2DTrackClip.", nameof(clip));
        if (entity.Bits == 0 || trackClip.Clip.IsEmpty)
            return;
        Active.Remove(trackClip.Id);
        var handle = _play(entity, trackClip);
        Active[trackClip.Id] = (trackClip.Track, handle, trackClip.FadeOutSeconds);
    }

    public void Evaluate(Entity entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineAnimator2DTrackClip trackClip)
            throw new ArgumentException("Animator2DTrackBinder requires a TimelineAnimator2DTrackClip.", nameof(clip));
        if (entity.Bits == 0 || !Active.ContainsKey(trackClip.Id))
            return;
        float sampleTime = MathF.Max(0f, localTime * trackClip.Speed);
        _seek(entity, trackClip.Track, sampleTime);
    }

    public void OnClipExit(Entity entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimator2DTrackClip trackClip)
            throw new ArgumentException("Animator2DTrackBinder requires a TimelineAnimator2DTrackClip.", nameof(clip));
        if (!Active.Remove(trackClip.Id, out var state))
            return;
        if (entity.Bits != 0)
            _stop(entity, state.Handle, state.Track, state.FadeOut);
    }

    private static PlaybackHandle PlayOnAnimator(Entity entity, TimelineAnimator2DTrackClip clip)
    {
        var animator = RequireAnimator(entity);
        AnimationFade? fade = clip.FadeInSeconds > 0f ? new AnimationFade(clip.FadeInSeconds, Ease.Linear) : null;
        var playback = animator.PlayTrack(clip.Track, clip.Clip, clip.Looped, clip.MixBlend, clip.Speed, fade);
        return playback.Handle;
    }

    private static void SeekOnAnimator(Entity entity, int track, float time) =>
        RequireAnimator(entity).SeekTrack(track, time);

    private static void StopOnAnimator(Entity entity, PlaybackHandle handle, int track, float fadeOut)
    {
        var animator = RequireAnimator(entity);
        if (handle.IsValid)
            animator.StopPlayback(handle, fadeOut > 0f ? PlaybackStop.BlendOut : PlaybackStop.Immediate);
        if (fadeOut > 0f)
            animator.SetEmptyTrack(track, new AnimationFade(fadeOut, Ease.Linear));
        else
            animator.ClearTrack(track);
    }

    private static Animator2D RequireAnimator(Entity entity) =>
        new Node(entity).Get<Animator2D>()
        ?? throw new InvalidOperationException("Timeline Animator2DTrack target does not have an Animator2D.");

    public ITimelineTrackCheckpoint CaptureCheckpoint(TimelineEvaluationContext context)
    {
        if (!context.Bindings.TryGetEntity(context.Track.BindingId, out var entity))
            throw new InvalidOperationException("Animator2DTrack binding is missing.");
        return new Checkpoint(this, entity, new(Active));
    }

    private sealed class Checkpoint(
        Animator2DTrackBinder binder,
        Entity entity,
        Dictionary<TimelineClipId, (int Track, PlaybackHandle Handle, float FadeOut)> active
    ) : ITimelineTrackCheckpoint
    {
        public void Validate(TimelineEvaluationContext context)
        {
            if (entity.Bits == 0)
                throw new InvalidOperationException("Animator2DTrack checkpoint entity is empty.");
        }

        public void Restore(TimelineEvaluationContext context)
        {
            binder.Active.Clear();
            foreach (var pair in active)
                binder.Active.Add(pair.Key, pair.Value);
        }
    }
}
