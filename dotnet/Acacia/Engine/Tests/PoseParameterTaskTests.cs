#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;
using Acacia.Engine.Behavior;
using Acacia.Engine.Input;
using Xunit;
using static Acacia.Engine.Tests.AnimationTaskNodes;

namespace Acacia.Engine.Tests;

/// <summary>Parameter tasks writing through native code, under deferred commands as a host's scripts do.</summary>
public class PoseParameterTaskTests
{
    private const string Key = "aim-source";

    // The keys a script declares for the entry a bind task names in its authored config.
    private static readonly BlackboardKey<float> FloatKey = new(Key);
    private static readonly BlackboardKey<bool> BoolKey = new(Key);
    private static readonly BlackboardKey<int> IntKey = new(Key);
    private static readonly BlackboardKey<Vector3> Vector3Key = new(Key);
    private static readonly BlackboardKey<string> StringKey = new(Key);

    private static bool NativeIsAvailable =>
        NativeFfiFixture.IsAvailable(
            "pose parameter tasks",
            ["acacia_animator3d_parameter_kind", .. AnimationNativeWorld.Exports]
        );

    private static PoseRig Rig(AnimationNativeWorld world, Entity entity)
    {
        var rig = new PoseRig(world, entity);
        world.Step(AnimationTaskBrain.FrameSeconds);
        return rig;
    }

    [Fact]
    public void ASetWritesItsValueAndSucceeds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        Assert.Equal(LayerStatus.Success, new AnimationTaskBrain(world, entity, SetFloat("speed", 2.5f)).Frame());
        Assert.Equal(LayerStatus.Success, new AnimationTaskBrain(world, entity, SetBool("armed", true)).Frame());
        Assert.Equal(LayerStatus.Success, new AnimationTaskBrain(world, entity, SetInt("combo", 3)).Frame());
        Assert.Equal(LayerStatus.Success, new AnimationTaskBrain(world, entity, SetVector3("aim", 1f, 2f, 3f)).Frame());

        Assert.Equal(2.5f, rig.Animator.Get(rig.Speed));
        Assert.True(rig.Animator.Get(rig.Armed));
        Assert.Equal(3, rig.Animator.Get(rig.Combo));
        Assert.Equal(new Vector3(1f, 2f, 3f), rig.Animator.Get(rig.Aim));
    }

    [Fact]
    public void ATaskArrivingBeforeTheGraphWaitsForIt()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        var rig = new PoseRig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, SetFloat("speed", 4f));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(LayerStatus.Success, brain.Frame());

        Assert.Equal(4f, rig.Animator.Get(rig.Speed));
    }

    [Fact]
    public void AGraphThatCannotArriveMakesEveryParameterUnknown()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity nothing = world.Spawn();
        world.AttachPoseAnimator(nothing, AssetRef<AnimationGraphAsset>.From(AssetId.New()));
        Entity broken = world.Spawn();
        world.AttachPoseAnimator(broken, world.Unloadable<AnimationGraphAsset>());

        foreach (Entity entity in new[] { nothing, broken })
        {
            var brain = new AnimationTaskBrain(world, entity, SetFloat("speed", 4f));
            Assert.Equal(LayerStatus.Failure, brain.RunToEnd());
            Assert.Equal(AnimationTaskFailureKind.UnknownParameter, brain.Failure);
        }
    }

    [Fact]
    public void AnOverrideLastsAsLongAsItsTask()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, SetFloat("speed", 5f, PoseParameterScope.WhileRunning));

        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(5f, rig.Animator.Get(rig.Speed));
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(5f, rig.Animator.Get(rig.Speed));

        brain.Stop();

        Assert.Equal(1f, rig.Animator.Get(rig.Speed));
    }

    [Fact]
    public void AnEndingOverrideLeavesANewerValueAlone()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, SetFloat("speed", 5f, PoseParameterScope.WhileRunning));
        brain.Frame();

        rig.Animator.Set(rig.Speed, 9f);
        brain.Stop();

        Assert.Equal(9f, rig.Animator.Get(rig.Speed));
    }

    [Fact]
    public void ABindFollowsTheBlackboardUntilItsTaskEnds()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, BindFloat("speed", Key));

        brain.Blackboard.Set(FloatKey, 2f);
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(2f, rig.Animator.Get(rig.Speed));

        brain.Blackboard.Set(FloatKey, 3f);
        Assert.Equal(LayerStatus.Running, brain.Frame());
        Assert.Equal(3f, rig.Animator.Get(rig.Speed));

        brain.Stop();
        Assert.Equal(1f, rig.Animator.Get(rig.Speed));
    }

    [Fact]
    public void EveryBindKindReachesTheAnimator()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        var armed = new AnimationTaskBrain(world, entity, BindBool("armed", Key));
        armed.Blackboard.Set(BoolKey, true);
        armed.Frame();
        var combo = new AnimationTaskBrain(world, entity, BindInt("combo", Key));
        combo.Blackboard.Set(IntKey, 7);
        combo.Frame();
        var aim = new AnimationTaskBrain(world, entity, BindVector3("aim", Key));
        aim.Blackboard.Set(Vector3Key, new Vector3(4f, 5f, 6f));
        aim.Frame();

        Assert.True(rig.Animator.Get(rig.Armed));
        Assert.Equal(7, rig.Animator.Get(rig.Combo));
        Assert.Equal(new Vector3(4f, 5f, 6f), rig.Animator.Get(rig.Aim));
    }

    [Fact]
    public void ABindWithNothingOnTheBlackboardIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        Rig(world, entity);

        var empty = new AnimationTaskBrain(world, entity, BindFloat("speed", Key));
        Assert.Equal(LayerStatus.Failure, empty.Frame());
        Assert.Equal(AnimationTaskFailureKind.MissingBlackboardValue, empty.Failure);

        var wrongType = new AnimationTaskBrain(world, entity, BindFloat("speed", Key));
        wrongType.Blackboard.Set(StringKey, "fast");
        Assert.Equal(LayerStatus.Failure, wrongType.Frame());
        Assert.Equal(AnimationTaskFailureKind.MissingBlackboardValue, wrongType.Failure);
    }

    [Fact]
    public void AFiredTriggerIsSetForTheNextEvaluationOnly()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        rig.Animator.SetDiagnosticsEnabled(true);

        var brain = new AnimationTaskBrain(world, entity, FireTrigger("go"));
        Assert.Equal(LayerStatus.Success, brain.Frame());
        Assert.True(rig.Animator.GetDiagnostics()!.Parameters.Triggers[0]);

        world.Frame(AnimationTaskBrain.FrameSeconds, () => { });
        Assert.False(rig.Animator.GetDiagnostics()!.Parameters.Triggers[0]);
    }

    public static TheoryData<BtNodeCase> WrongKinds() =>
        new()
        {
            new BtNodeCase(SetFloat("armed", 1f)),
            new BtNodeCase(SetBool("speed", true)),
            new BtNodeCase(SetInt("speed", 1)),
            new BtNodeCase(SetVector3("speed", 1f, 2f, 3f)),
            new BtNodeCase(FireTrigger("speed")),
            new BtNodeCase(SetFloat("go", 1f)),
            new BtNodeCase(BindFloat("armed", Key)),
            new BtNodeCase(BindBool("speed", Key)),
            new BtNodeCase(BindInt("aim", Key)),
            new BtNodeCase(BindVector3("combo", Key)),
        };

    [Theory]
    [MemberData(nameof(WrongKinds))]
    public void AParameterOfAnotherKindIsAnExplicitFailure(BtNodeCase node)
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, node.Node);

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.IncompatibleParameter, brain.Failure);
        Assert.Equal(1f, rig.Animator.Get(rig.Speed));
    }

    public static TheoryData<BtNodeCase> UnknownNames() =>
        new()
        {
            new BtNodeCase(SetFloat("nope", 1f)),
            new BtNodeCase(SetBool("nope", true)),
            new BtNodeCase(SetInt("nope", 1)),
            new BtNodeCase(SetVector3("nope", 1f, 2f, 3f)),
            new BtNodeCase(FireTrigger("nope")),
            new BtNodeCase(BindFloat("nope", Key)),
        };

    [Theory]
    [MemberData(nameof(UnknownNames))]
    public void AParameterTheGraphLacksIsAnExplicitFailure(BtNodeCase node)
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        Rig(world, entity);
        var brain = new AnimationTaskBrain(world, entity, node.Node);

        Assert.Equal(LayerStatus.Failure, brain.Frame());

        Assert.Equal(AnimationTaskFailureKind.UnknownParameter, brain.Failure);
    }

    [Fact]
    public void ANonFiniteValueIsAnExplicitFailureAndWritesNothing()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity entity = world.Spawn();
        PoseRig rig = Rig(world, entity);

        // A task's own configuration cannot hold one, so this comes off the blackboard.
        var nan = new AnimationTaskBrain(world, entity, BindFloat("speed", Key));
        nan.Blackboard.Set(FloatKey, float.NaN);
        Assert.Equal(LayerStatus.Failure, nan.Frame());
        Assert.Equal(AnimationTaskFailureKind.InvalidConfiguration, nan.Failure);

        var infinite = new AnimationTaskBrain(world, entity, BindVector3("aim", Key));
        infinite.Blackboard.Set(Vector3Key, new Vector3(1f, float.PositiveInfinity, 3f));
        Assert.Equal(LayerStatus.Failure, infinite.Frame());
        Assert.Equal(AnimationTaskFailureKind.InvalidConfiguration, infinite.Failure);

        Assert.Equal(1f, rig.Animator.Get(rig.Speed));
        Assert.Equal(Vector3.Zero, rig.Animator.Get(rig.Aim));
    }

    [Fact]
    public void AMissingAnimatorOrUnboundTargetIsAnExplicitFailure()
    {
        if (!NativeIsAvailable)
            return;
        using var world = new AnimationNativeWorld();
        Entity plain = world.Spawn();

        var missing = new AnimationTaskBrain(world, plain, SetFloat("speed", 1f));
        Assert.Equal(LayerStatus.Failure, missing.Frame());
        Assert.Equal(AnimationTaskFailureKind.MissingAnimator, missing.Failure);

        var unbound = new AnimationTaskBrain(world, plain, SetFloat("speed", 1f, target: 5));
        Assert.Equal(LayerStatus.Failure, unbound.Frame());
        Assert.Equal(AnimationTaskFailureKind.InvalidTarget, unbound.Failure);
    }
}
