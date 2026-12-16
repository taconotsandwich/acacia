#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Animation3D;

/// <param name="Playback">The key holding the state to follow.</param>
/// <param name="Channel">The playback channel's node in the graph.</param>
/// <param name="State">The state to queue.</param>
/// <param name="FadeSeconds">The blend into the follow-on. Zero cuts.</param>
/// <param name="Curve">The blend's shape.</param>
/// <param name="EarlyFadeSeconds">How long before the clip ends the follow-on starts.</param>
/// <param name="Sync">Where the follow-on's clips start.</param>
/// <param name="Completion">How long the task stays running.</param>
/// <param name="OnExit">How the follow-on leaves when the task ends first.</param>
/// <param name="Graph">The graph whose channels and states the editor offers; the task never reads it.</param>
public readonly record struct QueuePoseStateTaskConfig(
    [BehaviorTaskClaim(
        AnimationTasks.PlaybackKeyClaim,
        ZeroIsFree = true,
        HeldWhile = nameof(Completion),
        HeldValue = nameof(AnimationTaskCompletion.WhenFinished)
    )]
        PlaybackKey Playback,
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Channels, nameof(Graph))] AnimationNodeId Channel,
    [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.States, nameof(Graph), FilterFrom = nameof(Channel))]
        AnimationStateIndex State,
    float FadeSeconds = 0f,
    Ease Curve = default,
    float EarlyFadeSeconds = 0f,
    AnimationSync Sync = AnimationSync.None,
    AnimationTaskCompletion Completion = AnimationTaskCompletion.WhenFinished,
    PlaybackStop OnExit = PlaybackStop.BlendOut,
    AssetRef<AnimationGraphAsset> Graph = default
);
