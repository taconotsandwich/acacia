#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

internal sealed class SpriteTaskPlayback(SpriteAnimator animator, SpritePlayback playback, PlaybackOwner owner)
    : TaskPlayback
{
    // With the animator still there, what a sprite playback lost is its clip.
    internal override AnimationTaskFailureKind LostKind =>
        ComponentRegistry.TryGet<SpriteAnimator>(animator.Entity, out _)
            ? AnimationTaskFailureKind.MissingAsset
            : AnimationTaskFailureKind.PlaybackEnded;

    internal override PlaybackResult Result => playback.Result;

    internal override void Stop(PlaybackStop stop) => playback.Stop();

    internal override void Release()
    {
        if (owner == PlaybackOwner.None)
            playback.Release();
        else
            animator.ReleaseOwner(owner);
    }
}
