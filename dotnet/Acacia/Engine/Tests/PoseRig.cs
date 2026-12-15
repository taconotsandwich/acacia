#nullable enable

using Acacia.Engine.Animation3D;

namespace Acacia.Engine.Tests;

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
