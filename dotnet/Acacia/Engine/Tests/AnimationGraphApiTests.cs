using System.Numerics;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationGraphApiTests
{
    [Fact]
    public void AnimationGraph_BuildsTypedLocomotionDescriptor()
    {
        var skeleton = AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:hero"));
        var idleClip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:idle"));
        var walkClip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:walk"));
        var runClip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:run"));
        var jumpClip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:jump"));
        var upperBodyMask = AnimationBoneMask.From(0f, 1f, 1f);

        var graph = AnimationGraph.Create("HeroLocomotion", skeleton);
        var speed = graph.Float("speed");
        var grounded = graph.Bool("grounded", defaultValue: true);
        var jump = graph.Trigger("jump");
        var upperBody = graph.Slot("UpperBody");

        var idle = graph.Clip(idleClip);
        var locomotion = graph.BlendSpace1D(speed)
            .Entry(0f, walkClip)
            .Entry(1f, runClip)
            .Build();
        var groundedPose = graph.Blend(idle, locomotion, speed);
        var airPose = graph.Clip(jumpClip);
        var stateMachine = graph.StateMachine()
            .State("Grounded", groundedPose, "Locomotion")
            .State("Air", airPose)
            .Transition("Grounded", "Air", jump.Fired().Or(grounded.Is(false)), duration: 0.08f)
            .Transition("Air", "Grounded", grounded.Is(), duration: 0.12f)
            .Build();

        graph.Output(graph.MontageSlot(upperBody, stateMachine, upperBodyMask));
        var descriptor = graph.Build();

        Assert.Equal("HeroLocomotion", descriptor.Name);
        Assert.Equal(skeleton, descriptor.Skeleton);
        Assert.Equal(3, descriptor.Parameters.Count);
        Assert.Contains(descriptor.Parameters, parameter => parameter.Id == speed.Id && parameter.Kind == AnimationParameterKind.Float);
        Assert.Contains(descriptor.Parameters, parameter => parameter.Id == grounded.Id && parameter.Kind == AnimationParameterKind.Bool);
        Assert.Contains(descriptor.Parameters, parameter => parameter.Id == jump.Id && parameter.Kind == AnimationParameterKind.Trigger);
        Assert.Single(descriptor.Slots);
        Assert.Equal(upperBody, descriptor.Slots[0]);

        var stateNode = Assert.IsType<AnimationStateMachineNodeDescriptor>(
            descriptor.Nodes.Single(node => node.Kind == AnimationNodeKind.StateMachine));
        Assert.Equal(2, stateNode.States.Count);
        Assert.Equal(2, stateNode.Transitions.Count);
        Assert.Equal(AnimationConditionKind.Or, stateNode.Transitions[0].Condition.Kind);
        Assert.Equal(AnimationConditionKind.Trigger, stateNode.Transitions[0].Condition.Children[0].Kind);
        Assert.Equal(jump.Id, stateNode.Transitions[0].Condition.Children[0].Parameter);

        var montageNode = Assert.IsType<AnimationMontageSlotNodeDescriptor>(
            descriptor.Nodes.Single(node => node.Kind == AnimationNodeKind.MontageSlot));
        Assert.Equal(upperBody, montageNode.Slot);
        Assert.Equal(upperBodyMask, montageNode.Mask);
        Assert.Equal(montageNode.Id, descriptor.Output);

        var runtimeBytes = new AnimationGraphAsset { Descriptor = descriptor }.ToRuntimeBytes();
        Assert.Equal((byte)'A', runtimeBytes[0]);
        Assert.Equal((byte)'C', runtimeBytes[1]);
        Assert.Equal((byte)'A', runtimeBytes[2]);
        Assert.Equal((byte)'G', runtimeBytes[3]);
        Assert.True(runtimeBytes.Length > 32);
    }

    [Fact]
    public void AnimationGraph_BuildsProceduralNodesWithTypedTargets()
    {
        var clip = AssetRef<AnimationClipAsset>.From(AssetId.FromStableName("clip:aim"));
        var mirrorMap = AssetRef<MirrorMappingAsset>.From(AssetId.FromStableName("mirror:humanoid"));
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:locomotion"));

        var graph = AnimationGraph.Create("Procedural");
        var aimTarget = graph.Vector3("aimTarget", Vector3.UnitZ);
        var handTarget = graph.Vector3("handTarget");
        var hipTarget = graph.Vector3("hipTarget");
        var hipRotation = graph.Vector3("hipRotation");
        var pole = graph.Vector3("elbowPole", Vector3.UnitY);
        var weight = graph.Float("ikWeight", 1f);

        var source = graph.Clip(clip);
        var mirrored = graph.Mirror(source, mirrorMap);
        var twoBone = graph.IKTwoBone(mirrored, 4, 5, 6, handTarget, pole, weight);
        var lookAt = graph.LookAt(twoBone, new[] { new BoneIndex(1), new BoneIndex(2) }, aimTarget);
        var footPlacement = graph.FootPlacement(
            lookAt,
            leftFoot: 10,
            rightFoot: 20,
            leftIkChain: new[] { new BoneIndex(8), new BoneIndex(9), new BoneIndex(10) },
            rightIkChain: new[] { new BoneIndex(18), new BoneIndex(19), new BoneIndex(20) },
            hip: 0);
        var fullBodyIk = graph.FullBodyIK(
            footPlacement,
            new[] { graph.FullBodyIKEffector(0, hipTarget, hipRotation) });
        var motionMatch = graph.MotionMatch(database);
        var output = graph.AdditiveBlend(motionMatch, fullBodyIk, weight);

        graph.Output(output);
        var descriptor = graph.Build();

        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.Mirror);
        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.IKTwoBone);
        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.LookAt);
        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.FootPlacement);
        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.FullBodyIK);
        Assert.Contains(descriptor.Nodes, node => node.Kind == AnimationNodeKind.MotionMatch);
        Assert.Contains(descriptor.Parameters, parameter => parameter.Id == aimTarget.Id && parameter.Kind == AnimationParameterKind.Vector3);
        Assert.Equal(output.Id, descriptor.Output);
    }

    [Fact]
    public void AnimationGraph_RejectsInvalidAuthoringInput()
    {
        var graph = AnimationGraph.Create("Invalid");
        graph.Float("speed");

        Assert.Throws<InvalidOperationException>(() => graph.Float("speed"));
        Assert.Throws<ArgumentException>(() => graph.Clip(AssetRef<AnimationClipAsset>.Empty));
        Assert.Throws<InvalidOperationException>(() => AnimationGraph.Create("NoOutput").Build());
    }
}
