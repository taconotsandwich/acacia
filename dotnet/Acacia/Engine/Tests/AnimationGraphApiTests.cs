using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Animation2D;
using Acacia.Engine.Animation3D;
using Xunit;

namespace Acacia.Engine.Tests;

public class AnimationGraphApiTests
{
    private static Entity TestEntity => new Entity(0x0000000100000001UL);

    [Fact]
    public void AnimationGraph_BuildsTypedLocomotionDescriptor()
    {
        var skeleton = AssetRef<Skeleton3DAsset>.From(AssetId.FromStableName("skeleton:hero"));
        var idleClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:idle"));
        var walkClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:walk"));
        var runClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:run"));
        var jumpClip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:jump"));
        var upperBodyMask = BoneMask.From(0f, 1f, 1f);

        var graph = AnimationGraph3D.Create("HeroLocomotion", skeleton);
        var speed = graph.Float("speed");
        var grounded = graph.Bool("grounded", defaultValue: true);
        var jump = graph.Trigger("jump");
        var upperBody = graph.Slot("UpperBody");

        var idle = graph.Clip(idleClip);
        var locomotion = graph.BlendSpace1D(speed).Entry(0f, walkClip).Entry(1f, runClip).Build();
        var groundedPose = graph.Blend(idle, locomotion, speed);
        var airPose = graph.Clip(jumpClip);
        var channel = graph
            .PlaybackChannel()
            .State("Grounded", groundedPose, "Locomotion")
            .State("Air", airPose)
            .Build();

        graph.Output(graph.MontageSlot(upperBody, channel, upperBodyMask));
        var descriptor = graph.Build();

        Assert.Equal("HeroLocomotion", descriptor.Name);
        Assert.Equal(skeleton, descriptor.SkeletonId);
        Assert.Equal(3, descriptor.Parameters.Count);
        Assert.Contains(descriptor.Parameters, parameter =>
            parameter.Id == speed.Id && parameter.Kind == AnimationParameterKind.Float
        );
        Assert.Contains(descriptor.Parameters, parameter =>
            parameter.Id == grounded.Id && parameter.Kind == AnimationParameterKind.Bool
        );
        Assert.Contains(descriptor.Parameters, parameter =>
            parameter.Id == jump.Id && parameter.Kind == AnimationParameterKind.Trigger
        );
        Assert.Single(descriptor.Slots);
        Assert.Equal(upperBody, descriptor.Slots[0]);

        var stateNode = Assert.IsType<AnimationPlaybackChannelNodeDescriptor>(
            descriptor.Nodes.Single(node => node.Kind == AnimationNodeKind.PlaybackChannel)
        );
        Assert.Equal(new[] { "Grounded", "Air" }, stateNode.States.Select(state => state.Name));

        var montageNode = Assert.IsType<AnimationMontageSlotNodeDescriptor>(
            descriptor.Nodes.Single(node => node.Kind == AnimationNodeKind.MontageSlot)
        );
        Assert.Equal(upperBody, montageNode.Slot);
        Assert.Equal(upperBodyMask, montageNode.Mask);
        Assert.Equal(montageNode.Id, descriptor.Output);

        var runtimeBytes = AnimationGraphBinary.Write(descriptor);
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

        var graph = AnimationGraph3D.Create("Procedural");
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
            hip: 0
        );
        var fullBodyIk = graph.FullBodyIK(footPlacement, new[] { graph.FullBodyIKEffector(0, hipTarget, hipRotation) });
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
        Assert.Contains(descriptor.Parameters, parameter =>
            parameter.Id == aimTarget.Id && parameter.Kind == AnimationParameterKind.Vector3
        );
        Assert.Equal(output.Id, descriptor.Output);
    }

    [Fact]
    public void AnimationGraph_RejectsInvalidAuthoringInput()
    {
        var graph = AnimationGraph3D.Create("Invalid");
        graph.Float("speed");

        Assert.Throws<InvalidOperationException>(() => graph.Float("speed"));
        Assert.Throws<ArgumentException>(() => graph.Clip(AssetRef<AnimationClip3DAsset>.Empty));
        Assert.Throws<InvalidOperationException>(() => AnimationGraph3D.Create("NoOutput").Build());
    }

    [Fact]
    public void ParameterHandles_ShareOneInternedNamePerName()
    {
        var speed = new AnimationFloat(new AnimationParameterId(1), "speed");
        var again = new AnimationFloat(new AnimationParameterId(1), "speed");
        var armed = new AnimationBool(new AnimationParameterId(2), "armed");

        Assert.NotNull(speed.Interned);
        Assert.Same(speed.Interned, again.Interned);
        Assert.Same(speed.Interned, new AnimationBool(new AnimationParameterId(3), "speed").Interned);
        Assert.Same(speed.Interned, new AnimationInt(new AnimationParameterId(4), "speed").Interned);
        Assert.Same(speed.Interned, new AnimationTrigger(new AnimationParameterId(5), "speed").Interned);
        Assert.Same(speed.Interned, new AnimationVector3(new AnimationParameterId(6), "speed").Interned);
        Assert.Same(speed.Interned, AnimationParameterName.Of("speed"));
        Assert.NotSame(speed.Interned, armed.Interned);
        Assert.NotSame(speed.Interned, AnimationParameterName.Of("Speed"));
        Assert.Equal(speed, again);
        Assert.Null(default(AnimationFloat).Interned);
    }

    [Fact]
    public void AnimationParameterName_AsksForItsNumberOnce()
    {
        const string Text = "asks-for-its-number-once";
        var name = AnimationParameterName.Of(Text);
        var asked = new List<string>();
        uint Intern(string text)
        {
            asked.Add(text);
            return 41;
        }

        Assert.Equal(41u, name.Raw(Intern));
        Assert.Equal(41u, name.Raw(Intern));
        Assert.Equal(41u, AnimationParameterName.Of(Text).Raw(_ => 7));
        Assert.Equal(new[] { Text }, asked);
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
        Assert.Throws<ArgumentException>(() => animator.StopPlayback(default));
        Assert.Throws<ArgumentException>(() => animator.JumpToMontageSection(default, MontageSection.From("Intro")));
        Assert.Throws<ArgumentException>(() => animator.IsMontageActive(default));
        Assert.Throws<ArgumentException>(() => animator.TryGetBoneIndex("", out _));
    }

    [Fact]
    public void Animator3D_Graph_RejectsEmptyReferenceBeforeNativeCall()
    {
        var animator = new Animator3D(TestEntity);

        Assert.Throws<ArgumentException>(() => animator.GraphInstance = AssetRef<AnimationGraph3DAsset>.Empty);
    }

    [Fact]
    public void Animator3D_GraphInstance_IsPublicAnimationGraphAssetReferenceProperty()
    {
        var property = typeof(Animator3D).GetProperty("GraphInstance");

        Assert.NotNull(property);
        Assert.NotNull(property!.GetMethod);
        Assert.NotNull(property.SetMethod);
        Assert.True(property.GetMethod!.IsPublic);
        Assert.True(property.SetMethod!.IsPublic);
        Assert.Equal(typeof(AssetRef<AnimationGraph3DAsset>), property.PropertyType);
    }

    [Fact]
    public void AnimationGraphAsset_NamesTypedParameterHandles()
    {
        if (!NativeFfiFixture.IsAvailable("graph parameters", GraphParameterExports))
            return;
        using var world = new AnimationNativeWorld();
        using AssetHandle<AnimationGraph3DAsset> handle = LoadHeroGraph(world);
        AnimationGraph3DAsset graph = handle.Asset;

        Assert.Equal("speed", graph.Float("speed").Name);
        Assert.Equal("grounded", graph.Bool("grounded").Name);
        Assert.Equal("combo", graph.Int("combo").Name);
        Assert.Equal("jump", graph.Trigger("jump").Name);
        Assert.Equal("aim", graph.Vector3("aim").Name);
        Assert.Equal(graph.Float("speed"), graph.Float("speed"));
        Assert.NotEqual(graph.Float("speed"), graph.Float("lean"));
        Assert.Throws<ArgumentException>(() => graph.Float(" "));
        Assert.Throws<ArgumentException>(() => graph.Bool(""));
        Assert.Throws<ArgumentException>(() => graph.Int(" "));
        Assert.Throws<ArgumentException>(() => graph.Trigger(""));
        Assert.Throws<ArgumentNullException>(() => graph.Vector3(null!));
    }

    [Fact]
    public void AnimationGraphAsset_RefusesAParameterTheGraphDoesNotDeclare()
    {
        if (!NativeFfiFixture.IsAvailable("graph parameters", GraphParameterExports))
            return;
        using var world = new AnimationNativeWorld();
        using AssetHandle<AnimationGraph3DAsset> handle = LoadHeroGraph(world);
        AnimationGraph3DAsset graph = handle.Asset;

        Assert.Contains("'sped'", Assert.Throws<ArgumentException>(() => graph.Float("sped")).Message);
        Assert.Throws<ArgumentException>(() => graph.Bool("speed"));
        Assert.Throws<ArgumentException>(() => graph.Int("speed"));
        Assert.Throws<ArgumentException>(() => graph.Trigger("grounded"));
        Assert.Throws<ArgumentException>(() => graph.Vector3("speed"));
        Assert.Throws<InvalidOperationException>(() =>
            new AnimationGraph3DAsset(AssetId.New(), ulong.MaxValue).Float("speed")
        );
    }

    private static readonly string[] GraphParameterExports =
    [
        "acacia_animation_graph3d_parameter_kind",
        "acacia_asset_load_ref",
        .. AnimationNativeWorld.Exports,
    ];

    private static AssetHandle<AnimationGraph3DAsset> LoadHeroGraph(AnimationNativeWorld world)
    {
        AnimationGraph3D graph = AnimationGraph3D.Create("hero");
        graph.Float("speed");
        graph.Float("lean");
        graph.Bool("grounded");
        graph.Int("combo");
        graph.Trigger("jump");
        graph.Vector3("aim");
        graph.Output(graph.Clip(world.PoseClip(1f, "idle")));
        return Assets.Load(world.Graph(graph));
    }

    [Fact]
    public void SpriteAnimator_RejectsInvalidInputsBeforeNativeCalls()
    {
        var animator = new SpriteAnimator(TestEntity);

        Assert.Throws<ArgumentException>(() => animator.Play(AssetRef<SpriteAnimationClipAsset>.Empty));
        Assert.Throws<ArgumentOutOfRangeException>(() => animator.Speed = float.NaN);
    }

    [Fact]
    public void AnimationGraph_RejectsInvalidNumericAndConditionData()
    {
        var graph = AnimationGraph3D.Create("InvalidNumeric");
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:invalid"));
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:invalid"));
        var pose = graph.Clip(clip);
        var speed = graph.Float("speed");
        var target = graph.Vector3("target");
        var pole = graph.Vector3("pole");
        var weight = graph.Float("weight", 1f);

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraph3D.Create("BadFloat").Float("bad", float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            AnimationGraph3D.Create("BadVector").Vector3("bad", new Vector3(0f, float.PositiveInfinity, 0f))
        );
        Assert.Throws<ArgumentNullException>(() => BoneMask.From(null!));
        Assert.Throws<ArgumentOutOfRangeException>(() => BoneMask.From(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => BoneMask.From(1.1f));
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.Inertialize(pose, -0.01f));
        Assert.Throws<ArgumentNullException>(() => graph.IKChain(pose, null!, target, weight));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.IKChain(pose, new[] { new BoneIndex(0), new BoneIndex(1) }, target, weight, (ChainIKSolver)255)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.IKChain(pose, new[] { new BoneIndex(0), new BoneIndex(1) }, target, weight, maxIterations: 0)
        );
        Assert.Throws<ArgumentException>(() =>
            graph.IKChain(
                pose,
                new[] { new BoneIndex(0), new BoneIndex(1) },
                target,
                weight,
                pole: default(AnimationVector3)
            )
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.LookAt(pose, new[] { new BoneIndex(0) }, target, chainWeights: new[] { float.NaN })
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.FullBodyIKEffector(0, target, pole, positionAlpha: 1.1f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => graph.MotionMatch(database, queryRate: 0));
        Assert.Throws<ArgumentException>(() => graph.MotionMatch(database, desiredVelocity: default(AnimationVector3)));
        Assert.Throws<ArgumentException>(() => graph.MotionMatch(database, desiredFacing: default(AnimationVector3)));
    }

    [Fact]
    public void AnimationGraph_BuildersAreImmutableAfterBuild()
    {
        var graph = AnimationGraph3D.Create("BuilderGuards");
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:builder"));
        var pose = graph.Clip(clip);
        var speed = graph.Float("speed");

        var blendSpace = graph.BlendSpace1D(speed).Entry(0f, clip);
        blendSpace.Build();
        Assert.Throws<InvalidOperationException>(() => blendSpace.Entry(1f, clip));

        var channel = graph.PlaybackChannel().State("Idle", pose).State("Run", pose);
        channel.Build();
        Assert.Throws<InvalidOperationException>(() => channel.State("Jump", pose));

        Assert.Throws<ArgumentException>(() => graph.PlaybackChannel().State("Tagged", pose, ""));
        Assert.Throws<InvalidOperationException>(() => graph.PlaybackChannel().Build());
    }

    [Fact]
    public void AnimationGraph_SerializationRejectsMalformedDescriptors()
    {
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:serialize"));
        var graph = AnimationGraph3D.Create("SerializerGuards");
        var speed = graph.Float("speed");
        var pose = graph.Clip(clip);
        graph.Output(graph.LayerBlend(pose, pose, speed));
        var descriptor = graph.Build();

        var malformedMaskNode = new AnimationLayerBlendNodeDescriptor(
            new AnimationNodeId(100),
            pose.Id,
            pose.Id,
            speed.Id,
            new BoneMask(new[] { float.NaN })
        );
        var malformedGraph = new AnimationGraphDescriptor(
            "Malformed",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { malformedMaskNode },
            malformedMaskNode.Id
        );

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(malformedGraph));

        var emptyChannel = new AnimationPlaybackChannelNodeDescriptor(
            new AnimationNodeId(101),
            Array.Empty<AnimationStateDescriptor>()
        );
        var emptyChannelGraph = new AnimationGraphDescriptor(
            "EmptyChannel",
            default,
            descriptor.Parameters,
            descriptor.Slots,
            new AnimationNodeDescriptor[] { emptyChannel },
            emptyChannel.Id
        );

        Assert.Throws<InvalidOperationException>(() => AnimationGraphBinary.Write(emptyChannelGraph));
    }

    [Fact]
    public void AnimationGraph_MotionMatchSteeringWritesTheSharedFixture()
    {
        var skeleton = AssetRef<Skeleton3DAsset>.From(AssetId.FromStableName("skeleton:steering"));
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:steering"));
        var graph = AnimationGraph3D.Create("Steering", skeleton);
        var desiredVelocity = graph.Vector3("desiredVelocity", new Vector3(0f, 0f, 1.5f));
        var desiredFacing = graph.Vector3("desiredFacing", Vector3.UnitX);
        graph.Output(
            graph.MotionMatch(
                database,
                poseWeight: 0.8f,
                trajectoryWeight: 1.3f,
                queryRate: 4,
                inertializeDuration: 0.18f,
                changeThreshold: 0.27f,
                asyncQueries: true,
                desiredVelocity: desiredVelocity,
                desiredFacing: desiredFacing,
                steeringHalfLife: 0.4f
            )
        );

        // The Rust decoder test reads the same file: both writers must agree byte for byte.
        CheckSharedFixture("animation-graph-motion-match.bin", AnimationGraphBinary.Write(graph.Build()));
    }

    [Fact]
    public void AnimationGraph_MotionMatchDefaultsToNoSteering()
    {
        var database = AssetRef<MotionDatabaseAsset>.From(AssetId.FromStableName("motion-db:steering"));
        var graph = AnimationGraph3D.Create("Unsteered");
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
        var graph = AnimationGraph3D.Create("BadSteering");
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
            node.Id
        );

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(malformed));
    }

    [Fact]
    public void AnimationGraph_IKPoleAndAxisLimitsWriteTheSharedFixture()
    {
        var skeleton = AssetRef<Skeleton3DAsset>.From(AssetId.FromStableName("skeleton:ik"));
        var clip = AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:ik"));
        var graph = AnimationGraph3D.Create("IK", skeleton);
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
            softReach: 0.25f
        );
        var boneSetting = new AnimationFullBodyIKBoneSetting(
            2,
            RotationStiffness: 0.25f,
            PositionStiffness: 0.1f,
            PreferredAngles: new Vector3(10f, 0f, -5f),
            UsePreferredAngles: true,
            XLimit: AnimationAxisLimit.Free,
            YLimit: AnimationAxisLimit.Locked,
            ZLimit: AnimationAxisLimit.Limited(-0.5f, 0.75f)
        );
        graph.Output(
            graph.FullBodyIK(
                chain,
                new[] { graph.FullBodyIKEffector(4, target, targetRotation, 0.9f, 0.5f, 0.75f, 3) },
                new[] { boneSetting },
                new AnimationFullBodyIKSolverSettings(10, 1.2f, false, 1f, 1.1f, FullBodyIKRootBehavior.Pinned)
            )
        );

        // The Rust decoder test reads the same file: both writers must agree byte for byte.
        CheckSharedFixture("animation-graph-ik.bin", AnimationGraphBinary.Write(graph.Build()));
    }

    private static void CheckSharedFixture(string name, byte[] bytes)
    {
        var output = System.Environment.GetEnvironmentVariable("ACACIA_ANIMATION_GRAPH_FIXTURE_DIR");
        if (output is not null)
            File.WriteAllBytes(Path.Combine(output, name), bytes);
        var directory = output ?? Path.Combine(AppContext.BaseDirectory, "Fixtures");
        Assert.Equal(File.ReadAllBytes(Path.Combine(directory, name)), bytes);
    }

    [Theory]
    [InlineData(AnimationAxisLimitKind.Limited, 10f, -10f)]
    [InlineData(AnimationAxisLimitKind.Limited, float.NaN, 5f)]
    [InlineData(AnimationAxisLimitKind.Limited, 0f, float.PositiveInfinity)]
    [InlineData((AnimationAxisLimitKind)3, 0f, 0f)]
    public void AnimationGraph_FullBodyIKRejectsInvalidAxisLimits(
        AnimationAxisLimitKind kind,
        float minDegrees,
        float maxDegrees
    )
    {
        var limit = new AnimationAxisLimit(kind, minDegrees, maxDegrees);
        var graph = AnimationGraph3D.Create("BadAxisLimit");
        var target = graph.Vector3("target");
        var rotation = graph.Vector3("rotation");
        var pose = graph.Clip(AssetRef<AnimationClip3DAsset>.From(AssetId.FromStableName("clip:ik")));
        var effectors = new[] { graph.FullBodyIKEffector(2, target, rotation) };
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            graph.FullBodyIK(pose, effectors, new[] { new AnimationFullBodyIKBoneSetting(0, YLimit: limit) })
        );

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
            malformedNode.Id
        );

        Assert.Throws<ArgumentOutOfRangeException>(() => AnimationGraphBinary.Write(malformed));
    }
}
