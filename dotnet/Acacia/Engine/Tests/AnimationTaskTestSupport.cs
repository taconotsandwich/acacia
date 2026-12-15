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
        uint target = 0) =>
        Task(PlaySpriteClipTask.Id, BehaviorTaskConfig.Empty
            .With("Clip", BehaviorTaskValue.AssetRef(clip.Id))
            .With("Target", BehaviorTaskValue.Identifier(target))
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Replacement", BehaviorTaskValue.Choice(replacement.ToString()))
            .With("Completion", BehaviorTaskValue.Choice(completion.ToString())));

    internal static BtNode ObserveFinished(AnimationObservation mode = AnimationObservation.Check) =>
        Task(ObserveSpriteFinishedTask.Id, BehaviorTaskConfig.Empty
            .With("Mode", BehaviorTaskValue.Choice(mode.ToString())));

    internal static BtNode ObserveFrame(int frame, AnimationObservation mode = AnimationObservation.Wait) =>
        Task(ObserveSpriteFrameTask.Id, BehaviorTaskConfig.Empty
            .With("Frame", BehaviorTaskValue.Int(frame))
            .With("Mode", BehaviorTaskValue.Choice(mode.ToString())));

    internal static BtNode Wait(uint key, PlaybackWaitCondition until = PlaybackWaitCondition.Completed) =>
        Task(WaitForPlaybackTask.Id, BehaviorTaskConfig.Empty
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Until", BehaviorTaskValue.Choice(until.ToString())));

    internal static BtNode Stop(uint key, PlaybackStop stop = PlaybackStop.BlendOut) =>
        Task(StopPlaybackTask.Id, BehaviorTaskConfig.Empty
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Stop", BehaviorTaskValue.Choice(stop.ToString())));

    internal static BtNode PlayState(
        AnimationState state,
        uint key = 0,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop onExit = PlaybackStop.BlendOut,
        uint target = 0) =>
        Task(PlayPoseStateTask.Id, BehaviorTaskConfig.Empty
            .With("Channel", BehaviorTaskValue.Identifier(state.Channel.Value))
            .With("State", BehaviorTaskValue.Identifier(state.Index))
            .With("Target", BehaviorTaskValue.Identifier(target))
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
            .With("OnExit", BehaviorTaskValue.Choice(onExit.ToString())));

    internal static BtNode QueueState(
        uint key,
        AnimationState state,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished) =>
        Task(QueuePoseStateTask.Id, BehaviorTaskConfig.Empty
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Channel", BehaviorTaskValue.Identifier(state.Channel.Value))
            .With("State", BehaviorTaskValue.Identifier(state.Index))
            .With("Completion", BehaviorTaskValue.Choice(completion.ToString())));

    internal static BtNode PlayMontage(
        AssetRef<MontageAsset> montage,
        uint key = 0,
        AnimationTaskCompletion completion = AnimationTaskCompletion.WhenFinished,
        PlaybackStop onExit = PlaybackStop.BlendOut) =>
        Task(PlayMontageTask.Id, BehaviorTaskConfig.Empty
            .With("Montage", BehaviorTaskValue.AssetRef(montage.Id))
            .With("Playback", BehaviorTaskValue.Identifier(key))
            .With("Completion", BehaviorTaskValue.Choice(completion.ToString()))
            .With("OnExit", BehaviorTaskValue.Choice(onExit.ToString())));

    internal static BtNode ObserveTag(string tag, AnimationObservation mode = AnimationObservation.Check) =>
        Task(ObservePoseTagTask.Id, BehaviorTaskConfig.Empty
            .With("Tag", BehaviorTaskValue.String(tag))
            .With("Mode", BehaviorTaskValue.Choice(mode.ToString())));

    internal static BtNode ObserveSlot(string slot, AnimationObservation mode = AnimationObservation.Check) =>
        Task(ObserveMontageSlotTask.Id, BehaviorTaskConfig.Empty
            .With("Slot", BehaviorTaskValue.String(slot))
            .With("Mode", BehaviorTaskValue.Choice(mode.ToString())));

    internal static BtNode SetFloat(
        string parameter,
        float value,
        PoseParameterScope scope = PoseParameterScope.Persist,
        uint target = 0) =>
        Task(SetPoseFloatTask.Id, Parameter(parameter, target)
            .With("Value", BehaviorTaskValue.Float(value))
            .With("Scope", BehaviorTaskValue.Choice(scope.ToString())));

    internal static BtNode SetBool(string parameter, bool value) =>
        Task(SetPoseBoolTask.Id, Parameter(parameter).With("Value", BehaviorTaskValue.Bool(value)));

    internal static BtNode SetInt(string parameter, int value) =>
        Task(SetPoseIntTask.Id, Parameter(parameter).With("Value", BehaviorTaskValue.Int(value)));

    internal static BtNode SetVector3(string parameter, float x, float y, float z) =>
        Task(SetPoseVector3Task.Id, Parameter(parameter)
            .With("X", BehaviorTaskValue.Float(x))
            .With("Y", BehaviorTaskValue.Float(y))
            .With("Z", BehaviorTaskValue.Float(z)));

    internal static BtNode FireTrigger(string parameter) =>
        Task(FirePoseTriggerTask.Id, Parameter(parameter));

    internal static BtNode BindFloat(string parameter, string key) =>
        Task(BindPoseFloatTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindBool(string parameter, string key) =>
        Task(BindPoseBoolTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindInt(string parameter, string key) =>
        Task(BindPoseIntTask.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    internal static BtNode BindVector3(string parameter, string key) =>
        Task(BindPoseVector3Task.Id, Parameter(parameter).With("BlackboardKey", BehaviorTaskValue.String(key)));

    private static BehaviorTaskConfig Parameter(string parameter, uint target = 0) =>
        BehaviorTaskConfig.Empty
            .With("Parameter", BehaviorTaskValue.String(parameter))
            .With("Target", BehaviorTaskValue.Identifier(target));
}

/// <summary>
/// A behavior on a native animator. Each frame ticks it under deferred commands and then runs the
/// frame's animation, in the order a host does, so what a task reads is what a game would.
/// </summary>
internal sealed class AnimationTaskBrain
{
    internal const float FrameSeconds = 0.25f;

    private readonly AnimationNativeWorld _world;

    internal AnimationTaskBrain(AnimationNativeWorld world, EntityRef owner, BtNode root)
    {
        _world = world;
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        Oracle = new ManagedBehaviorOracle(builder.Build(), new LeafTable()) { Owner = owner };
    }

    internal ManagedBehaviorOracle Oracle { get; }

    internal Blackboard Blackboard => Oracle.Blackboard;

    internal AnimationTaskFailureKind? Failure => Blackboard.LastAnimationFailure()?.Kind;

    internal LayerStatus Frame()
    {
        _world.Frame(FrameSeconds, () => Oracle.Tick(FrameSeconds));
        return Oracle.Status;
    }

    /// <summary>Run frames until the behavior ends, for what takes the asset server its own time.</summary>
    internal LayerStatus RunToEnd()
    {
        DateTime giveUp = DateTime.UtcNow.AddSeconds(30);
        while (Frame() == LayerStatus.Running)
        {
            if (DateTime.UtcNow > giveUp)
                throw new TimeoutException("The behavior kept running.");
            Thread.Sleep(1);
        }

        return Oracle.Status;
    }

    /// <summary>Run frames until <paramref name="reached"/> holds, for what takes the asset server its own time.</summary>
    internal LayerStatus RunUntil(Func<bool> reached)
    {
        DateTime giveUp = DateTime.UtcNow.AddSeconds(30);
        while (!reached())
        {
            if (DateTime.UtcNow > giveUp)
                throw new TimeoutException("The behavior never got there.");
            Frame();
            Thread.Sleep(1);
        }

        return Oracle.Status;
    }

    /// <summary>End every activation, under deferred commands as a host's script phase does.</summary>
    internal void Stop() => _world.Frame(0f, () => Oracle.Stop());

    internal TaskPlayback Held(uint key) =>
        Blackboard.Tasks().Keyed(new PlaybackKey(key)).Current!;

    internal PlaybackResult LastResult(uint key) =>
        Blackboard.LastPlaybackResult(new PlaybackKey(key));
}

/// <summary>A graph on a native pose animator with something to read back of every kind.</summary>
internal sealed class PoseRig
{
    internal const string SlotName = "Upper";
    internal const string StateTag = "shooting";
    internal const float ClipSeconds = 2 * AnimationTaskBrain.FrameSeconds;

    internal PoseRig(AnimationNativeWorld world, EntityRef entity)
    {
        AnimationGraph graph = AnimationGraph.Create("task-rig");
        Speed = graph.Float("speed", 1f);
        Armed = graph.Bool("armed");
        Combo = graph.Int("combo");
        Aim = graph.Vector3("aim");
        graph.Trigger("go");
        AnimationSlot slot = graph.Slot(SlotName);
        AnimationPlaybackChannelBuilder channel = graph.PlaybackChannel();
        Idle = channel.AddState("Idle", graph.Clip(world.PoseClip(100f, "calm")));
        Shot = channel.AddState("Shot", graph.Clip(Clip = world.PoseClip(ClipSeconds, "firing")), StateTag);
        Land = channel.AddState("Land", graph.Clip(world.PoseClip(ClipSeconds, "landing")));
        graph.Output(graph.MontageSlot(slot, channel.Build()));
        Animator = world.AttachPoseAnimator(entity, world.Graph(graph));
    }

    internal AssetRef<AnimationClipAsset> Clip { get; }

    internal AnimationFloat Speed { get; }

    internal AnimationBool Armed { get; }

    internal AnimationInt Combo { get; }

    internal AnimationVector3 Aim { get; }

    internal AnimationState Idle { get; }

    internal AnimationState Shot { get; }

    internal AnimationState Land { get; }

    internal Animator3D Animator { get; }

    /// <summary>Whether a clip the animator is sampling is inside its tag.</summary>
    internal bool Shows(string tag) => Animator.IsTagActive(new AnimationTag(tag));

    /// <summary>Whether a montage holds the rig's slot.</summary>
    internal bool SlotHeld => Animator.IsSlotActiveByName(SlotName);
}
