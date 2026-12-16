#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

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

    /// <summary>
    /// Run frames until <paramref name="reached"/> holds, for what takes the asset server its own time.
    /// </summary>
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

    internal TaskPlayback Held(uint key) => Blackboard.Tasks().Keyed(new PlaybackKey(key)).Current!;

    internal PlaybackResult LastResult(uint key) => Blackboard.LastPlaybackResult(new PlaybackKey(key));
}
