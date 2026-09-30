using System.Numerics;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationGraphApiTests
{
    private static EntityRef TestEntity => new(new Entity { Bits = 0x0000000100000001UL });

    [Fact]
    public void AnimationGraph_BuildsTypedLocomotionDescriptor()
    {
        var skeleton = AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:hero"));
        var idleClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:idle"));
        var walkClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:walk"));
        var runClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:run"));
        var jumpClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:jump"));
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
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:aim"));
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
        Assert.Throws<ArgumentException>(() => graph.Clip(AssetRef<AnimationClip3DAsset>.Empty));
        Assert.Throws<InvalidOperationException>(() => AnimationGraph.Create("NoOutput").Build());
    }

    [Fact]
    public void Animator3D_RejectsInvalidInputsBeforeNativeCalls()
    {
        var animator = new Animator3D(TestEntity);
        var speed = new AnimationFloat(new AnimationParameterId(1), "speed");
        var target = new AnimationVector3(new AnimationParameterId(2), "target");

        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Speed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.RootMotionMode = (RootMotionMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.UpdateMode = (AnimationUpdateMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(speed, float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Set(target, new Vector3(float.NaN, 0f, 0f)));
        Assert.Throws<ArgumentException>(() => animator.StopMontage(default));
        Assert.Throws<ArgumentException>(() => animator.JumpToMontageSection(default, MontageSection.From("Intro")));
        Assert.Throws<ArgumentException>(() => animator.IsMontageActive(default));
        Assert.Throws<ArgumentException>(() => animator.GetBoneIndex(""));
    }

    [Fact]
    public void Animator3D_Graph_RejectsEmptyReferenceBeforeNativeCall()
    {
        var animator = new Animator3D(TestEntity);

        Assert.Throws<ArgumentException>(() => animator.Graph = AssetRef<AnimationGraphAsset>.Empty);
    }

    [Fact]
    public void Animator3D_Graph_IsPublicAnimationGraphAssetReferenceProperty()
    {
        var property = typeof(Animator3D).GetProperty("Graph");

        Assert.NotNull(property);
        Assert.NotNull(property!.GetMethod);
        Assert.NotNull(property.SetMethod);
        Assert.True(property.GetMethod!.IsPublic);
        Assert.True(property.SetMethod!.IsPublic);
        Assert.Equal(typeof(AssetRef<AnimationGraphAsset>), property.PropertyType);
    }

    [Fact]
    public void Animator2D_RejectsInvalidInputsBeforeNativeCalls()
    {
        var animator = new Animator2D(TestEntity);

        Assert.Throws<ArgumentException>(() => animator.Play(AssetRef<AnimationClip2D>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Speed = float.NaN);
    }

    [Fact]
    public void AnimationGraph_RejectsInvalidNumericAndConditionData()
    {
        var graph = AnimationGraph.Create("InvalidNumeric");
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:invalid"));
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:invalid"));
        var pose = graph.Clip(clip);
        var speed = graph.Float("speed");
        var target = graph.Vector3("target");
        var pole = graph.Vector3("pole");
        var weight = graph.Float("weight", 1f);

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraph.Create("BadFloat").Float("bad", float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraph.Create("BadVector").Vector3("bad", new Vector3(0f, float.PositiveInfinity, 0f)));
        Assert.Throws<ArgumentNullException>(() => AnimationBoneMask.From(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationBoneMask.From(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationBoneMask.From(1.1f));
        Assert.Throws<ArgumentException>(() => default(AnimationFloat).GreaterThan(1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => speed.GreaterThan(float.NaN));
        Assert.Throws<ArgumentException>(() => AnimationCondition.ClipEnded().And(default));
        Assert.Throws<ArgumentException>(() => default(AnimationCondition).Not());
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.Inertialize(pose, -0.01f));
        Assert.Throws<ArgumentNullException>(() => graph.IKChain(pose, null!, target, weight));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.IKChain(pose, new[] { new BoneIndex(0), new BoneIndex(1) }, target, weight, (ChainIKSolver)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.IKChain(pose, new[] { new BoneIndex(0), new BoneIndex(1) }, target, weight, maxIterations: 0));
        Assert.Throws<ArgumentException>(() => graph.IKChain(pose, new[] { new BoneIndex(0), new BoneIndex(1) }, target, weight, pole: default(AnimationVector3)));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.LookAt(pose, new[] { new BoneIndex(0) }, target, chainWeights: new[] { float.NaN }));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.FullBodyIKEffector(0, target, pole, positionAlpha: 1.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.MotionMatch(database, queryRate: 0));
        Assert.Throws<ArgumentException>(() => graph.MotionMatch(database, desiredVelocity: default(AnimationVector3)));
        Assert.Throws<ArgumentException>(() => graph.MotionMatch(database, desiredFacing: default(AnimationVector3)));
    }

    [Fact]
    public void AnimationGraph_BuildersAreImmutableAfterBuildAndAnyIsExact()
    {
        var graph = AnimationGraph.Create("BuilderGuards");
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:builder"));
        var pose = graph.Clip(clip);
        var speed = graph.Float("speed");

        var blendSpace = graph.BlendSpace1D(speed).Entry(0f, clip);
        blendSpace.Build();
        Assert.Throws<InvalidOperationException>(() => blendSpace.Entry(1f, clip));

        var stateMachine = graph.StateMachine()
            .State("Idle", pose)
            .State("Run", pose)
            .Transition("Idle", "Run", speed.GreaterThan(0.1f));
        stateMachine.Build();
        Assert.Throws<InvalidOperationException>(() => stateMachine.State("Jump", pose));

        Assert.Throws<ArgumentException>(() => graph.StateMachine().State(AnimationStateMachineBuilder.AnyState, pose));
        Assert.Throws<ArgumentException>(() => graph.StateMachine().State("Tagged", pose, ""));

        var lowerAny = graph.StateMachine()
            .State("IdleLower", pose)
            .State("RunLower", pose)
            .Transition("any", "RunLower", speed.GreaterThan(0.1f));
        Assert.Throws<InvalidOperationException>(() => lowerAny.Build());

        var exactAny = graph.StateMachine()
            .State("IdleExact", pose)
            .State("RunExact", pose)
            .Transition(AnimationStateMachineBuilder.AnyState, "RunExact", speed.GreaterThan(0.1f))
            .Build();
        Assert.False(exactAny.Id.IsEmpty);
    }

    [Fact]
    public void AnimationGraph_SerializationRejectsMalformedDescriptors()
    {
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:serialize"));
        var graph = AnimationGraph.Create("SerializerGuards");
        var speed = graph.Float("speed");
        var pose = graph.Clip(clip);
        graph.Output(graph.LayerBlend(pose, pose, speed));
        var descriptor = graph.Build();

        var malformedMaskNode = new AnimationLayerBlendNodeDescriptor(
            new AnimationNodeId(100),
            pose.Id,
            pose.Id,
            speed.Id,
            new AnimationBoneMask(new[] { float.NaN }));
        var malformedGraph = new AnimationGraphDescriptor(
            "Malformed",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { malformedMaskNode },
            malformedMaskNode.Id);

        Assert.Throws<ArgumentOutOfRangeException>(() => new AnimationGraphAsset { Descriptor = malformedGraph }.ToRuntimeBytes());

        var malformedCondition = new AnimationConditionDescriptor(
            AnimationConditionKind.Float,
            speed.Id,
            AnimationCompareOp.Greater,
            float.NaN,
            0,
            false,
            Array.Empty<AnimationConditionDescriptor>());
        var malformedStateMachine = new AnimationStateMachineNodeDescriptor(
            new AnimationNodeId(101),
            new[] { new AnimationStateDescriptor("Idle", pose.Id, Array.Empty<string>()) },
            new[] { new AnimationTransitionDescriptor("Idle", "Idle", malformedCondition, 0.1f, 0, true) });
        var malformedConditionGraph = new AnimationGraphDescriptor(
            "MalformedCondition",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { malformedStateMachine },
            malformedStateMachine.Id);

        Assert.Throws<ArgumentOutOfRangeException>(() => new AnimationGraphAsset { Descriptor = malformedConditionGraph }.ToRuntimeBytes());
    }

    [Fact]
    public void AnimationGraph_MotionMatchSteeringWritesTheSharedFixture()
    {
        var skeleton = AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:steering"));
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:steering"));
        var graph = AnimationGraph.Create("Steering", skeleton);
        var desiredVelocity = graph.Vector3("desiredVelocity", new Vector3(0f, 0f, 1.5f));
        var desiredFacing = graph.Vector3("desiredFacing", Vector3.UnitX);
        graph.Output(graph.MotionMatch(
            database,
            poseWeight: 0.8f,
            trajectoryWeight: 1.3f,
            queryRate: 4,
            inertializeDuration: 0.18f,
            changeThreshold: 0.27f,
            asyncQueries: true,
            desiredVelocity: desiredVelocity,
            desiredFacing: desiredFacing,
            steeringHalfLife: 0.4f));

        // The Rust decoder test reads the same file: both writers must agree byte for byte.
        var fixture = File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", "animation-graph-motion-match.bin"));
        Assert.Equal(fixture, AnimationGraphBinary.Write(graph.Build()));
    }

    [Fact]
    public void AnimationGraph_MotionMatchDefaultsToNoSteering()
    {
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:steering"));
        var graph = AnimationGraph.Create("Unsteered");
        graph.Output(graph.MotionMatch(database));

        var node = Assert.IsType<AnimationMotionMatchNodeDescriptor>(Assert.Single(graph.Build().Nodes));
        Assert.False(node.AsyncQueries);
        Assert.Null(node.DesiredVelocity);
        Assert.Null(node.DesiredFacing);
        Assert.Equal(0.35f, node.SteeringHalfLife);
    }

    [Theory]
    [InlineData(0f)]
    [InlineData(-0.5f)]
    [InlineData(float.NaN)]
    [InlineData(float.PositiveInfinity)]
    public void AnimationGraph_MotionMatchRejectsSteeringHalfLifeThatIsNotFiniteAndPositive(float halfLife)
    {
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:steering"));
        var graph = AnimationGraph.Create("BadSteering");
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.MotionMatch(database, steeringHalfLife: halfLife));

        graph.Output(graph.MotionMatch(database));
        var descriptor = graph.Build();
        var node = Assert.IsType<AnimationMotionMatchNodeDescriptor>(Assert.Single(descriptor.Nodes));
        var malformed = new AnimationGraphDescriptor(
            "MalformedSteering",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { node with { SteeringHalfLife = halfLife } },
            node.Id);

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(malformed));
    }

    [Fact]
    public void AnimationGraph_IKPoleAndAxisLimitsWriteTheSharedFixture()
    {
        var skeleton = AssetRef<SkeletonAsset>.From(AssetId.FromStableName("skeleton:ik"));
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:ik"));
        var graph = AnimationGraph.Create("IK", skeleton);
        var target = graph.Vector3("target", new Vector3(0.5f, 1.5f, 0.25f));
        var pole = graph.Vector3("pole", new Vector3(0f, 1f, 2f));
        var weight = graph.Float("weight", 1f);
        var targetRotation = graph.Vector3("targetRotation");
        var chain = graph.IKChain(
            graph.Clip(clip),
            new BoneIndex[] { 1, 2, 3, 4 },
            target,
            weight,
            ChainIKSolver.Ccd,
            maxIterations: 12,
            convergenceThreshold: 0.002f,
            pole: pole,
            softReach: 0.25f);
        var boneSetting = new AnimationFullBodyIKBoneSetting(
            2,
            RotationStiffness: 0.25f,
            PositionStiffness: 0.1f,
            PreferredAngles: new Vector3(10f, 0f, -5f),
            UsePreferredAngles: true,
            XLimit: AnimationAxisLimit.Free,
            YLimit: AnimationAxisLimit.Locked,
            ZLimit: AnimationAxisLimit.Limited(-30f, 45f));
        graph.Output(graph.FullBodyIK(
            chain,
            new[] { graph.FullBodyIKEffector(4, target, targetRotation, 0.9f, 0.5f, 0.75f, 3) },
            new[] { boneSetting },
            new AnimationFullBodyIKSolverSettings(10, 1.2f, false, 60f, 1.1f, FullBodyIKRootBehavior.Pinned)));

        // The Rust decoder test reads the same file: both writers must agree byte for byte.
        var fixture = File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures", "animation-graph-ik.bin"));
        Assert.Equal(fixture, AnimationGraphBinary.Write(graph.Build()));
    }

    [Theory]
    [InlineData(AnimationAxisLimitKind.Limited, 10f, -10f)]
    [InlineData(AnimationAxisLimitKind.Limited, float.NaN, 5f)]
    [InlineData(AnimationAxisLimitKind.Limited, 0f, float.PositiveInfinity)]
    [InlineData((AnimationAxisLimitKind)3, 0f, 0f)]
    public void AnimationGraph_FullBodyIKRejectsInvalidAxisLimits(AnimationAxisLimitKind kind, float minDegrees, float maxDegrees)
    {
        var limit = new AnimationAxisLimit(kind, minDegrees, maxDegrees);
        var graph = AnimationGraph.Create("BadAxisLimit");
        var target = graph.Vector3("target");
        var rotation = graph.Vector3("rotation");
        var pose = graph.Clip(AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:ik")));
        var effectors = new[] { graph.FullBodyIKEffector(2, target, rotation) };
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.FullBodyIK(pose, effectors, new[] { new AnimationFullBodyIKBoneSetting(0, YLimit: limit) }));

        graph.Output(graph.FullBodyIK(pose, effectors, new[] { new AnimationFullBodyIKBoneSetting(0) }));
        var descriptor = graph.Build();
        var node = Assert.IsType<AnimationFullBodyIKNodeDescriptor>(descriptor.Nodes[1]);
        var malformedNode = node with { BoneSettings = new[] { node.BoneSettings[0] with { YLimit = limit } } };
        var malformed = new AnimationGraphDescriptor(
            "MalformedAxisLimit",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { descriptor.Nodes[0], malformedNode },
            malformedNode.Id);

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(malformed));
    }
}
