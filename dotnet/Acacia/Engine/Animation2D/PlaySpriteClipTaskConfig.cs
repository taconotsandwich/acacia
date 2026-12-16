#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <param name="Clip">The clip to play.</param>
/// <param name="Target">The animator to play it on.</param>
/// <param name="Playback">Where other tasks can find the playback.</param>
/// <param name="Speed">Playback speed multiplier, which stays on the animator afterwards.</param>
/// <param name="Replacement">What to do when the animator is already playing.</param>
/// <param name="Completion">How long the task stays running.</param>
public readonly record struct PlaySpriteClipTaskConfig(
    AssetRef<SpriteAnimationClipAsset> Clip,
    [BehaviorTaskClaim(
        "sprite-animator",
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        AnimatorTarget Target = default,
    [BehaviorTaskClaim(
        AnimationTasks.PlaybackKeyClaim,
        ZeroIsFree = true,
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        PlaybackKey Playback = default,
    float Speed = 1f,
    SpriteReplacement Replacement = SpriteReplacement.Interrupt,
    AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished
);
