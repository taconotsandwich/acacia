#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed class PoseTaskPlayback(Animator3D animator, AnimationPlayback playback, PlaybackOwner owner)
    : TaskPlayback
{
    internal override PlaybackResult Result => playback.Result;

    internal override void Stop(PlaybackStop stop) => playback.Stop(stop);

    internal override void Release()
    {
        if (owner == PlaybackOwner.None)
            playback.Release();
        else
            animator.ReleaseOwner(owner);
    }

    /// <summary>Queue a state after this one. It takes this playback's owner, so one release ends both.</summary>
    internal PoseTaskPlayback Then(AnimationState state, AnimationFade fade, float earlyFade, AnimationSync sync) =>
        new(animator, playback.Then(state, fade, earlyFade, sync), owner);
}
