#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <param name="Montage">The montage to play.</param>
/// <param name="Target">The animator to play it on.</param>
/// <param name="Playback">Where other tasks can find the playback.</param>
/// <param name="Speed">Playback speed multiplier; negative plays backwards.</param>
/// <param name="Replacement">What happens to a montage already holding the slot.</param>
/// <param name="Completion">How long the task stays running.</param>
/// <param name="OnExit">How the montage leaves when the task ends first.</param>
public readonly record struct PlayMontageTaskConfig(
    [BehaviorTaskClaim(
        "montage",
        With = new[] { nameof(Target) },
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        AssetRef<MontageAsset> Montage,
    AnimatorTarget Target = default,
    [BehaviorTaskClaim(
        AnimationTasks.PlaybackKeyClaim,
        ZeroIsFree = true,
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        PlaybackKey Playback = default,
    float Speed = 1f,
    SlotReplacement Replacement = SlotReplacement.BlendOut,
    AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
    PlaybackStop OnExit = PlaybackStop.BlendOut
);
