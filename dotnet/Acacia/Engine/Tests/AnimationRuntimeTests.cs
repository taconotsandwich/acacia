using System.Numerics;
using System.Text;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationRuntimeTests
{
    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "pose playback",
            ["acacia_animator3d_parameter_kind", .. AnimationNativeWorld.Exports]
        );

    private static PoseRig Rig(AnimationNativeWorld world, Entity entity)
    {
        var rig = new PoseRig(world, entity);
        world.Step(PoseRig.FrameSeconds);
        return rig;
    }

    [Fact]
    public void InvalidSettingsFailBeforeNativeDispatch()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationRuntime.StreamingBudget = new(float.NaN, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationRuntime.StreamingBudget = new(-1, 1));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationRuntime.SetEvaluationCadence(new byte[] { 1, 0 }));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationRuntime.SetEvaluationCadence(new byte[257]));
        var animator = new Animator3D(new Entity(1));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SetDiagnosticsEnabled(true, -1));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.SetDiagnosticsEnabled(true, 257));
    }

    [Fact]
    public void SnapshotReadsTypedParametersTransitionsAndMotionQueriesWithoutReflection()
    {
        const string json = """
            {"graph":"00000000-0000-0000-0000-000000000001",
             "parameters":{
              "floats":[0.5],"bools":[true],"ints":[-3],"triggers":[false],"vec3s":[[1,2,3]],"revision":17},
             "playback_channels":[{
              "node":2,"state":1,"normalized_time":null,
              "transition":{"target":2,"target_normalized_time":0.25,"progress":0.5,"frozen":true}}],
             "clips":[{"clip_id":"00000000-0000-0000-0000-000000000002","previous_cursor":0.2,"cursor":0.3,"weight":1}],
             "motion_matches":[{"node":3,"database":"00000000-0000-0000-0000-000000000003","clip_index":1,"cursor":0.4,
              "query":{"features":[1,2],
               "candidates":[{"frame":4000000000,"clip_index":1,"time":0.4,"cost":10,"group_costs":[1,2,3,4]}],
               "accepted":true,"seconds_since_query":0.1}}]}
            """;
        var snapshot = AnimatorDiagnosticsSnapshot.Parse(Encoding.UTF8.GetBytes(json));
        Assert.Equal(new AssetId(Guid.Parse("00000000-0000-0000-0000-000000000001")), snapshot.Graph);
        Assert.Equal(0.5f, snapshot.Parameters.Floats[0]);
        Assert.True(snapshot.Parameters.Bools[0]);
        Assert.Equal(-3, snapshot.Parameters.Ints[0]);
        Assert.False(snapshot.Parameters.Triggers[0]);
        Assert.Equal(new Vector3(1, 2, 3), snapshot.Parameters.Vectors[0]);
        Assert.Equal(17UL, snapshot.Parameters.Revision);
        Assert.Null(snapshot.PlaybackChannels[0].NormalizedTime);
        Assert.Equal(0.5f, snapshot.PlaybackChannels[0].Transition!.Progress);
        Assert.True(snapshot.PlaybackChannels[0].Transition!.Frozen);
        Assert.Equal(0.3f, snapshot.Clips[0].Cursor);
        Assert.True(snapshot.MotionMatches[0].Query!.Accepted);
        Assert.Equal(4000000000UL, snapshot.MotionMatches[0].Query!.Candidates[0].Frame);
        Assert.Equal(new float[] { 1, 2, 3, 4 }, snapshot.MotionMatches[0].Query!.Candidates[0].GroupCosts);
    }

    [Fact]
    public void ClockPropertiesRejectInvalidNamesBeforeNativeDispatch()
    {
        var entity = new Entity(1);
        var spriteAnimator = new SpriteAnimator(entity);
        var animator3d = new Animator3D(entity);

        Assert.Throws<ArgumentNullException>(() => spriteAnimator.Clock = null!);
        Assert.Throws<ArgumentException>(() => spriteAnimator.Clock = "");
        Assert.Throws<ArgumentException>(() => spriteAnimator.Clock = " game");
        Assert.Throws<ArgumentException>(() => spriteAnimator.Clock = new string('a', 65));

        Assert.Throws<ArgumentNullException>(() => animator3d.Clock = null!);
        Assert.Throws<ArgumentException>(() => animator3d.Clock = "");
        Assert.Throws<ArgumentException>(() => animator3d.Clock = " real");
        Assert.Throws<ArgumentException>(() => animator3d.Clock = new string('a', 65));
    }

    [Fact]
    public void DirectPlayThenAndSeekRoundTripThroughNative()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        AnimationPlayback shot = rig.Animator.PlayState(rig.Shot);
        AnimationPlayback land = shot.Then(rig.Land);
        world.Step(PoseRig.FrameSeconds);
        Assert.Equal(PlaybackResult.Active, shot.Result);
        Assert.True(rig.Shows("firing"));

        rig.Animator.SeekState(rig.Shot, 1f);
        world.Step(PoseRig.FrameSeconds);
        Assert.Equal(PlaybackResult.Completed, shot.Result);
        Assert.Equal(PlaybackResult.Active, land.Result);
        Assert.True(rig.Shows("landing"));

        land.Stop(PlaybackStop.Immediate);
        world.Step(PoseRig.FrameSeconds);
        Assert.Equal(PlaybackResult.Cancelled, land.Result);
    }

    [Fact]
    public void Animator3DClockIsolatesGameRealAndCustomClocksThroughNative()
    {
        Assert.True(NativeIsAvailable);
        using var world = new AnimationNativeWorld();
        PoseRig gameRig = Rig(world, world.Spawn());
        PoseRig realRig = Rig(world, world.Spawn());
        PoseRig customRig = Rig(world, world.Spawn());

        Assert.Equal(Time.GameClock, gameRig.Animator.Clock);
        realRig.Animator.Clock = Time.RealClock;
        customRig.Animator.Clock = "cutscene";
        Assert.Equal(Time.RealClock, realRig.Animator.Clock);
        Assert.Equal("cutscene", customRig.Animator.Clock);

        Time.AddClock("cutscene");
        Time.SetClockScale("cutscene", 2f);
        Time.TimeScale = 0f;

        AnimationPlayback gamePlay = gameRig.Animator.PlayState(gameRig.Shot);
        AnimationPlayback realPlay = realRig.Animator.PlayState(realRig.Shot);
        AnimationPlayback customPlay = customRig.Animator.PlayState(customRig.Shot);

        float halfStep = PoseRig.ClipSeconds * 0.6f;
        world.Step(halfStep);
        Assert.Equal(PlaybackResult.Active, gamePlay.Result);
        Assert.Equal(PlaybackResult.Active, realPlay.Result);
        Assert.Equal(PlaybackResult.Completed, customPlay.Result);

        world.Step(halfStep);
        Assert.Equal(PlaybackResult.Active, gamePlay.Result);
        Assert.Equal(PlaybackResult.Completed, realPlay.Result);
    }

    [Fact]
    public void Animator3DParametersRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "3D animator parameters",
                [
                    "acacia_animation_intern_parameter_name",
                    "acacia_animator3d_set_float",
                    "acacia_animator3d_set_vec3",
                    "acacia_animator3d_get_float",
                    "acacia_animator3d_get_vec3",
                    .. AnimationNativeWorld.Exports,
                ]
            )
        )
            return;
        using var world = new AnimationNativeWorld();
        AnimationGraph3D graph = AnimationGraph3D.Create("parameters");
        AnimationFloat speed = graph.Float("speed", 1f);
        AnimationFloat lean = graph.Float("lean", 0.5f);
        AnimationBool grounded = graph.Bool("grounded");
        AnimationInt combo = graph.Int("combo");
        AnimationVector3 aim = graph.Vector3("aim");
        AnimationTrigger fire = graph.Trigger("fire");
        graph.Output(graph.Clip(world.PoseClip(100f, "calm")));
        Animator3D animator = world.AttachPoseAnimator(world.Spawn(), world.Graph(graph));
        world.Step(PoseRig.FrameSeconds);
        Assert.Equal(1f, animator.Get(speed));

        animator.Set(speed, 3.5f);
        animator.Set(grounded, true);
        animator.Set(combo, -7);
        animator.Set(aim, new Vector3(1f, 2f, 3f));
        animator.Trigger(fire);

        foreach (bool stepped in new[] { false, true })
        {
            if (stepped)
                world.Step(PoseRig.FrameSeconds);
            Assert.Equal(3.5f, animator.Get(speed));
            Assert.Equal(0.5f, animator.Get(lean));
            Assert.True(animator.Get(grounded));
            Assert.Equal(-7, animator.Get(combo));
            Assert.Equal(new Vector3(1f, 2f, 3f), animator.Get(aim));
        }

        Assert.Throws<InvalidOperationException>(() => animator.Set(new AnimationFloat(default, "missing"), 1f));
        Assert.Throws<InvalidOperationException>(() => animator.Get(new AnimationFloat(default, "grounded")));
        Assert.Throws<InvalidOperationException>(() => animator.Trigger(new AnimationTrigger(default, "speed")));
    }

    [Fact]
    public void Animator2DParametersRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D animator parameters",
                [
                    "acacia_animation_intern_parameter_name",
                    "acacia_animator2d_set_float",
                    "acacia_animator2d_set_trigger",
                    "acacia_animator2d_get_float",
                    .. AnimationNativeWorld.Exports,
                ]
            )
        )
            return;
        using var world = new AnimationNativeWorld();
        Animator2D animator = world.AttachAnimator2D(world.Spawn());
        world.Step(PoseRig.FrameSeconds);
        var speed = new AnimationFloat(default, "speed");
        var grounded = new AnimationBool(default, "grounded");
        var combo = new AnimationInt(default, "combo");
        Assert.Equal(0f, animator.Get(speed));

        animator.Set(speed, 3.5f);
        animator.Set(grounded, true);
        animator.Set(combo, -7);
        animator.Trigger(new AnimationTrigger(default, "fire"));

        foreach (bool stepped in new[] { false, true })
        {
            if (stepped)
                world.Step(PoseRig.FrameSeconds);
            Assert.Equal(3.5f, animator.Get(speed));
            Assert.True(animator.Get(grounded));
            Assert.Equal(-7, animator.Get(combo));
        }

        Assert.Throws<InvalidOperationException>(() => animator.Set(new AnimationFloat(default, "missing"), 1f));
        Assert.Throws<InvalidOperationException>(() => animator.Get(new AnimationFloat(default, "grounded")));
        Assert.Throws<InvalidOperationException>(() => animator.Trigger(new AnimationTrigger(default, "speed")));
    }
}
