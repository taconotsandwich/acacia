#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;

namespace Acacia.Engine.Tests;

/// <summary>A native pose animator on a playback channel of tagged clips, whose first state idles.</summary>
internal sealed class PoseRig
{
    internal const float FrameSeconds = 0.25f;
    internal const float ClipSeconds = 2 * FrameSeconds;

    internal PoseRig(AnimationNativeWorld world, Entity entity)
    {
        AnimationGraph3D graph = AnimationGraph3D.Create("pose-rig");
        AnimationPlaybackChannelBuilder channel = graph.PlaybackChannel();
        channel.AddState("Idle", graph.Clip(world.PoseClip(100f, "calm")));
        Shot = channel.AddState("Shot", graph.Clip(world.PoseClip(ClipSeconds, "firing")));
        Land = channel.AddState("Land", graph.Clip(world.PoseClip(ClipSeconds, "landing")));
        graph.Output(channel.Build());
        Animator = world.AttachPoseAnimator(entity, world.Graph(graph));
    }

    internal AnimationState Shot { get; }

    internal AnimationState Land { get; }

    internal Animator3D Animator { get; }

    /// <summary>Whether a clip the animator is sampling is inside its tag.</summary>
    internal bool Shows(string tag) => Animator.IsTagActive(new AnimationTag(tag));
}
