#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Animation3D;

/// <param name="Channel">The playback channel's node in the graph.</param>
/// <param name="State">The state within that channel.</param>
/// <param name="Target">The animator to play it on.</param>
/// <param name="Playback">Where other tasks can find the playback.</param>
/// <param name="FadeSeconds">The blend from the pose shown. Zero cuts.</param>
/// <param name="Curve">The blend's shape.</param>
/// <param name="Restart">What happens when the state already shows.</param>
/// <param name="Sync">Where the state's clips start.</param>
/// <param name="Completion">How long the task stays running.</param>
/// <param name="OnExit">How the state leaves when the task ends first.</param>
/// <param name="Graph">The graph whose channels and states the editor offers; the task never reads it.</param>
public readonly record struct PlayPoseStateTaskConfig(
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Channels, nameof(Graph))]
    [BehaviorTaskClaim(
        "pose-channel",
        With = new[] { nameof(Target) },
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        AnimationNodeId Channel,
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.States, nameof(Graph), FilterFrom = nameof(Channel))]
        AnimationStateIndex State,
    AnimatorTarget Target = default,
    [BehaviorTaskClaim(
        AnimationTasks.PlaybackKeyClaim,
        ZeroIsFree = true,
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        PlaybackKey Playback = default,
    float FadeSeconds = 0f,
    Ease Curve = default,
    AnimationRestart Restart = AnimationRestart.Restart,
    AnimationSync Sync = AnimationSync.None,
    AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
    PlaybackStop OnExit = PlaybackStop.BlendOut,
    AssetRef<AnimationGraphAsset> Graph = default
);
