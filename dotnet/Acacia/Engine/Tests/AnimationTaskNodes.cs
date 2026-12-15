#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Behavior;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>Behavior nodes for the animation tasks, configured the way a compiled graph configures them.</summary>
internal static class AnimationTaskNodes
{
    internal static BtNode PlaySprite(
        AssetRef<SpriteAnimationClipAsset> clip,
        uint key = 0,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished,
        SpriteReplacement replacement = SpriteReplacement.Interrupt,
        uint target = 0
    ) =>
        Task(
            PlaySpriteClipTask.Id,
            BehaviorTaskConfig
                .Empty.With("Clip", BehaviorTaskValue.AssetRef(clip.Id))
                .With("Target", BehaviorTaskValue.Identifier(target))
                .With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Replacement", BehaviorTaskValue.Choice(replacement.ToString()))
                .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
        );

    internal static BtNode ObserveFinished(AnimationObservation mode = AnimationObservation.Check) =>
        Task(
            ObserveSpriteFinishedTask.Id,
            BehaviorTaskConfig.Empty.With("Mode", BehaviorTaskValue.Choice(mode.ToString()))
        );

    internal static BtNode ObserveFrame(int frame, AnimationObservation mode = AnimationObservation.Wait) =>
        Task(
            ObserveSpriteFrameTask.Id,
            BehaviorTaskConfig
                .Empty.With("Frame", BehaviorTaskValue.Int(frame))
                .With("Mode", BehaviorTaskValue.Choice(mode.ToString()))
        );

    internal static BtNode Wait(uint key, PlaybackWaitCondition until = PlaybackWaitCondition.Completed) =>
        Task(
            WaitForPlaybackTask.Id,
            BehaviorTaskConfig
                .Empty.With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Until", BehaviorTaskValue.Choice(until.ToString()))
        );

    internal static BtNode Stop(uint key, PlaybackStop stop = PlaybackStop.BlendOut) =>
        Task(
            StopPlaybackTask.Id,
            BehaviorTaskConfig
                .Empty.With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Stop", BehaviorTaskValue.Choice(stop.ToString()))
        );

    internal static BtNode PlayState(
        AnimationState state,
        uint key = 0,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop onExit = PlaybackStop.BlendOut,
        uint target = 0
    ) =>
        Task(
            PlayPoseStateTask.Id,
            BehaviorTaskConfig
                .Empty.With("Channel", BehaviorTaskValue.Identifier(state.Channel.Value))
                .With("State", BehaviorTaskValue.Identifier(state.Index))
                .With("Target", BehaviorTaskValue.Identifier(target))
                .With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
                .With("OnExit", BehaviorTaskValue.Choice(onExit.ToString()))
        );

    internal static BtNode QueueState(
        uint key,
        AnimationState state,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished
    ) =>
        Task(
            QueuePoseStateTask.Id,
            BehaviorTaskConfig
                .Empty.With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Channel", BehaviorTaskValue.Identifier(state.Channel.Value))
                .With("State", BehaviorTaskValue.Identifier(state.Index))
                .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
        );

    internal static BtNode PlayMontage(
        AssetRef<MontageAsset> montage,
        uint key = 0,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop onExit = PlaybackStop.BlendOut
    ) =>
        Task(
            PlayMontageTask.Id,
            BehaviorTaskConfig
                .Empty.With("Montage", BehaviorTaskValue.AssetRef(montage.Id))
                .With("Playback", BehaviorTaskValue.Identifier(key))
                .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
                .With("OnExit", BehaviorTaskValue.Choice(onExit.ToString()))
        );

    internal static BtNode ObserveTag(string tag, AnimationObservation mode = AnimationObservation.Check) =>
        Task(
            ObservePoseTagTask.Id,
            BehaviorTaskConfig
                .Empty.With("Tag", BehaviorTaskValue.String(tag))
                .With("Mode", BehaviorTaskValue.Choice(mode.ToString()))
        );

    internal static BtNode ObserveSlot(string slot, AnimationObservation mode = AnimationObservation.Check) =>
        Task(
            ObserveMontageSlotTask.Id,
            BehaviorTaskConfig
                .Empty.With("Slot", BehaviorTaskValue.String(slot))
                .With("Mode", BehaviorTaskValue.Choice(mode.ToString()))
        );

    internal static BtNode SetFloat(
        string parameter,
        float value,
        PoseParameterScope scope = PoseParameterScope.Persist,
        uint target = 0
    ) =>
        Task(
            SetPoseFloatTask.Id,
            Parameter(parameter, target)
                .With("Value", BehaviorTaskValue.Float(value))
                .With("Scope", BehaviorTaskValue.Choice(scope.ToString()))
        );

    internal static BtNode SetBool(string parameter, bool value) =>
        Task(SetPoseBoolTask.Id, Parameter(parameter).With("Value", BehaviorTaskValue.Bool(value)));

    internal static BtNode SetInt(string parameter, int value) =>
        Task(SetPoseIntTask.Id, Parameter(parameter).With("Value", BehaviorTaskValue.Int(value)));

    internal static BtNode SetVector3(string parameter, float x, float y, float z) =>
        Task(
            SetPoseVector3Task.Id,
            Parameter(parameter)
                .With("X", BehaviorTaskValue.Float(x))
                .With("Y", BehaviorTaskValue.Float(y))
                .With("Z", BehaviorTaskValue.Float(z))
        );

    internal static BtNode FireTrigger(string parameter) => Task(FirePoseTriggerTask.Id, Parameter(parameter));

    internal static BtNode BindFloat(string parameter, string key) =>
        Task(BindPoseFloatTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindBool(string parameter, string key) =>
        Task(BindPoseBoolTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindInt(string parameter, string key) =>
        Task(BindPoseIntTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindVector3(string parameter, string key) =>
        Task(BindPoseVector3Task.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    private static BehaviorTaskConfig Parameter(string parameter, uint target = 0) =>
        BehaviorTaskConfig
            .Empty.With("Parameter", BehaviorTaskValue.String(parameter))
            .With("Target", BehaviorTaskValue.Identifier(target));
}
