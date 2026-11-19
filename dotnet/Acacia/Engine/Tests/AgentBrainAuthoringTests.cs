#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.Gameplay;
using Xunit;
using static Acacia.Engine.Behavior.LayerStatus;

namespace Acacia.Engine.Tests;

public class AgentBrainValidatorTests
{
    [Fact]
    public void Brain_WithMissingLeaves_ThrowsContractException_NamingThem()
    {
        // PatrolBrain assigned EnemyBrain's graph: it lacks SeesTarget/IsDead/
        // AmmoAvailable/EnterCombat/ExitCombat/TickIdle/Attack.
        var brain = BrainTestHarness.CreateBrain<PatrolBrain>();
        var graph = EnemyBrain.BuildGraph();

        var ex = Assert.Throws<BehaviorContractException>(
            () => BrainTestHarness.BindAndValidate(brain, graph));
        Assert.Equal(typeof(PatrolBrain), ex.BrainType);
        Assert.Contains(new LeafRequirement("SeesTarget", LeafKind.Condition), ex.MissingLeaves);
        Assert.Contains(new LeafRequirement("Attack", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains(nameof(EnemyBrain.Attack), ex.Message);
    }

    [Fact]
    public void Brain_WithMissingLeaves_RejectsManagedDriverConstruction()
    {
        Assert.Throws<BehaviorContractException>(
            () => BrainTestHarness.Drive<PatrolBrain>(EnemyBrain.BuildGraph(), out _));
    }

    [Fact]
    public void Brain_WithNoGraph_ThrowsClearError()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();

        var ex = Assert.Throws<InvalidOperationException>(() => brain.EnsureInitialized());
        Assert.Contains("no behavior graph", ex.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Brain_Graph_IsHeldInTheScriptBlob()
    {
        var brain = DetachedScripts.Create<DetachedBrain>();
        var graph = AssetRef<BehaviorGraphAsset>.From(Guid.Parse("00000000-0000-0000-0000-0000000000b1"));

        brain.Graph = graph;

        Assert.Equal(graph, brain.Graph);
    }

    [Fact]
    public void Brain_SatisfyingContract_BindsAllRequiredLeaves()
    {
        var brain = BrainTestHarness.CreateBrain<EnemyBrain>();
        var asset = EnemyBrain.BuildGraph();

        var table = BrainTestHarness.BindAndValidate(brain, asset);

        foreach (var requirement in asset.RequiredLeaves)
        {
            Assert.True(table.Contains(requirement.Name, requirement.Kind));
        }
    }

    [Fact]
    public void Brain_WithRightNameWrongKind_ThrowsContractException()
    {
        var brain = BrainTestHarness.CreateBrain<WrongKindBrain>();
        var graph = WrongKindBrain.BuildGraphRequiringTask();

        var ex = Assert.Throws<BehaviorContractException>(
            () => BrainTestHarness.BindAndValidate(brain, graph));
        Assert.Contains(new LeafRequirement("Work", LeafKind.Task), ex.MissingLeaves);
        Assert.Contains("Task 'Work'", ex.Message);
    }
}

// ============================================================================
//  Tests: BehaviorGraphAsset metadata + binary round-trip
// ============================================================================

public class BehaviorGraphAssetTests
{
    [Fact]
    public void RequiredLeaves_CollectsAllDistinctLeafNames_ExcludingRegions()
    {
        var asset = EnemyBrain.BuildGraph();
        var required = asset.RequiredLeaves;

        // Conditions, actions, and BT task/condition leaves, de-duplicated by name and kind.
        Assert.Contains(new LeafRequirement("SeesTarget", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("IsDead", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("AmmoAvailable", LeafKind.Condition), required);
        Assert.Contains(new LeafRequirement("EnterCombat", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("ExitCombat", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("TickIdle", LeafKind.Action), required);
        Assert.Contains(new LeafRequirement("Attack", LeafKind.Task), required);

        // The BT Run target / region names are NOT leaves.
        Assert.DoesNotContain(required, leaf => leaf.Name == "CombatTree");
        Assert.DoesNotContain(required, leaf => leaf.Name == "AI");

        // Distinct.
        Assert.Equal(required.Count, required.Distinct().Count());
    }

    [Fact]
    public void RequiredLeaves_KeepsSameNameWhenKindsDiffer()
    {
        var builder = new GraphBuilder();
        builder.Fsm("Root", initial: "A", root: true)
            .State("A", onUpdate: new[] { "Shared" })
            .State("B")
            .Transition("A", "B", condition: "Shared");

        var asset = new BehaviorGraphAsset(builder.Build());

        Assert.Contains(new LeafRequirement("Shared", LeafKind.Action), asset.RequiredLeaves);
        Assert.Contains(new LeafRequirement("Shared", LeafKind.Condition), asset.RequiredLeaves);
        Assert.Equal(2, asset.RequiredLeaves.Count);
    }

    [Fact]
    public void TargetBrain_IsCarried()
    {
        var asset = EnemyBrain.BuildGraph();
        Assert.Equal(typeof(EnemyBrain).FullName, asset.TargetBrain);
    }

    [Fact]
    public void ToRuntimeBytes_HasMagicAndVersionHeader()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        Assert.True(bytes.Length > 16);
        Assert.Equal((byte)'A', bytes[0]);
        Assert.Equal((byte)'C', bytes[1]);
        Assert.Equal((byte)'B', bytes[2]);
        Assert.Equal((byte)'G', bytes[3]);
    }

    [Fact]
    public void ToRuntimeBytes_WithoutDescriptor_Throws()
    {
        var asset = new BehaviorGraphAsset();
        Assert.Throws<InvalidOperationException>(() => asset.ToRuntimeBytes());
    }

    [Fact]
    public void BinaryRoundTrip_PreservesFsmTopologyAndMetadata()
    {
        var original = EnemyBrain.BuildGraph();
        var bytes = original.ToRuntimeBytes();
        var restored = BehaviorGraphAsset.FromRuntimeBytes(bytes);

        AssertGraphEqual(original, restored);
        Assert.Equal(original.TargetBrain, restored.TargetBrain);
        Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
    }

    [Fact]
    public void BinaryRoundTrip_PreservesBehaviorTreeNodes()
    {
        // A graph exercising every BT node-bearing field: policies, decorators,
        // counts, seconds, abort policy, guard/run references.
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(
            Bt.Selector(
                Bt.Parallel(ParallelPolicy.RequireAll,
                    Bt.Repeat(Bt.Task("a"), count: 3),
                    Bt.Cooldown(2.5f, Bt.Task("b"))),
                Bt.Guard("guardCond", Bt.Invert(Bt.Timeout(1.25f, Bt.Wait(0.5f))), AbortPolicy.Both),
                Bt.Run("Sub")));
        builder.Bt("Sub").Root(Bt.Condition("subCond"));

        var original = new BehaviorGraphAsset(builder.Build(), targetBrain: "X");
        var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

        AssertGraphEqual(original, restored);
    }

    [Fact]
    public void BinaryRoundTrip_PreservesTransitionDetails()
    {
        var builder = new GraphBuilder();
        builder.Fsm("AI", initial: "A", root: true)
            .State("A", terminal: Failure)
            .State("B", body: "Body")
            .Transition("A", "B", priority: 7, delay: 1.5f, condition: "c", guard: "g")
            .Transition("B", "A", on: Success, priority: 2);
        builder.Bt("Body").Root(Bt.Task("t"));

        var original = new BehaviorGraphAsset(builder.Build());
        var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

        AssertGraphEqual(original, restored);
    }

    [Fact]
    public void AcaciaDataEnvelope_RoundTripsThroughDataBridge()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var original = EnemyBrain.BuildGraph();

        Assert.Equal(
            0,
            DataBridge.CacheDataAsset(id, TestDataPayload.Encode(original.ToAcaciaDataToml())));

        var restored = Assert.IsType<BehaviorGraphAsset>(DataBridge.GetCached(id));
        AssertGraphEqual(original, restored);
        Assert.Equal(original.TargetBrain, restored.TargetBrain);
        Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
    }

    [Fact]
    public void AcaciaDataEnvelope_DeclaresCompiledRuntimePayloadContract()
    {
        var toml = EnemyBrain.BuildGraph().ToAcaciaDataToml();

        Assert.StartsWith($"type = \"{BehaviorGraphAsset.AcaciaDataTypeName}\"", toml);
        Assert.Contains($"{BehaviorGraphAsset.AcaciaDataRuntimeBytesBase64Field} = \"", toml);
        Assert.DoesNotContain("regions", toml, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("states", toml, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void AcaciaDataEnvelope_ReloadsCachedBehaviorGraphInPlace()
    {
        DataBridge.ClearCache();
        var id = AssetId.New();
        var original = EnemyBrain.BuildGraph();
        var replacement = PatrolBrain.BuildGraph();

        Assert.Equal(
            0,
            DataBridge.CacheDataAsset(id, TestDataPayload.Encode(original.ToAcaciaDataToml())));
        var cached = Assert.IsType<BehaviorGraphAsset>(DataBridge.GetCached(id));

        Assert.Equal(
            0,
            DataBridge.ReloadCachedDataAsset(
                id,
                TestDataPayload.Encode(replacement.ToAcaciaDataToml())));

        Assert.Same(cached, DataBridge.GetCached(id));
        AssertGraphEqual(replacement, cached);
        Assert.Equal(replacement.TargetBrain, cached.TargetBrain);
        Assert.Equal(replacement.RequiredLeaves, cached.RequiredLeaves);
    }

    [Fact]
    public void BinaryRoundTrip_DeterministicStress_PreservesManyMixedGraphs()
    {
        for (var seed = 0; seed < 64; seed++)
        {
            var original = BuildStressGraph(seed);
            var restored = BehaviorGraphAsset.FromRuntimeBytes(original.ToRuntimeBytes());

            AssertGraphEqual(original, restored);
            Assert.Equal(original.TargetBrain, restored.TargetBrain);
            Assert.Equal(original.RequiredLeaves, restored.RequiredLeaves);
        }
    }

    [Fact]
    public void FromRuntimeBytes_RejectsBadMagic()
    {
        var bytes = new byte[] { (byte)'X', (byte)'X', (byte)'X', (byte)'X', 1, 0, 0, 0 };
        Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(bytes));
    }

    [Fact]
    public void FromRuntimeBytes_RejectsTrailingBytes()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        var withTrailing = bytes.Concat(new byte[] { 1 }).ToArray();

        Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(withTrailing));
    }

    [Fact]
    public void AnAuthoredSourceSection_SurvivesTheRoundTripUntilTheGraphIsReplaced()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        byte[] section = [3, 0, 0, 0, 7, 8, 9];

        var read = BehaviorGraphAsset.FromRuntimeBytes(bytes.Concat(section).ToArray());

        Assert.Equal(section, read.ToRuntimeBytes()[bytes.Length..]);

        read.Descriptor = read.Descriptor;

        Assert.Equal(bytes, read.ToRuntimeBytes());
    }

    [Fact]
    public void ASourceSectionThatDoesNotHoldTheRestOfTheBytes_IsRefused()
    {
        var bytes = EnemyBrain.BuildGraph().ToRuntimeBytes();
        byte[] section = [4, 0, 0, 0, 7, 8, 9];

        Assert.Throws<System.IO.InvalidDataException>(
            () => BehaviorGraphAsset.FromRuntimeBytes(bytes.Concat(section).ToArray()));
    }

    [Fact]
    public void FromRuntimeBytes_DeterministicTruncationStress_RejectsMalformedPayloads()
    {
        var bytes = BuildStressGraph(seed: 17).ToRuntimeBytes();
        var step = Math.Max(1, bytes.Length / 32);

        for (var length = 0; length < bytes.Length; length += step)
        {
            var truncated = bytes.Take(length).ToArray();
            Assert.Throws<System.IO.InvalidDataException>(() => BehaviorGraphAsset.FromRuntimeBytes(truncated));
        }
    }

    [Fact]
    public void BtNode_RejectsMalformedShapeAtConstruction()
    {
        Assert.Throws<ArgumentException>(() => new BtNode(BtNodeKind.Invert, children: Array.Empty<BtNode>()));
    }

    private static BehaviorGraphAsset BuildStressGraph(int seed)
    {
        var builder = new GraphBuilder();
        var stateCount = 2 + (seed % 5);
        var fsm = builder.Fsm("AI", initial: "S0", root: true);

        for (var i = 0; i < stateCount; i++)
        {
            var body = i % 2 == 0 ? $"Body{i}" : null;
            var terminal = i == stateCount - 1
                ? (seed % 2 == 0 ? Success : Failure)
                : (LayerStatus?)null;

            fsm.State(
                $"S{i}",
                onEnter: new[] { $"Enter_{seed}_{i}" },
                onUpdate: new[] { $"Update_{seed}_{i}" },
                onExit: new[] { $"Exit_{seed}_{i}" },
                body: body,
                terminal: terminal);

            if (body is not null)
            {
                builder.Bt(body).Root(BuildStressBt(seed, i));
            }
        }

        for (var i = 0; i < stateCount - 1; i++)
        {
            fsm.Transition(
                $"S{i}",
                $"S{i + 1}",
                priority: (seed + i) % 4,
                delay: ((seed + i) % 3) * 0.05f,
                condition: $"CanAdvance_{seed}_{i}",
                guard: i % 2 == 0 ? $"Guard_{seed}_{i}" : null);
        }

        fsm.Transition($"S{stateCount - 1}", "S0", on: Success, priority: seed % 3);
        return new BehaviorGraphAsset(builder.Build(), targetBrain: $"StressBrain{seed}");
    }

    private static BtNode BuildStressBt(int seed, int stateIndex)
    {
        return ((seed + stateIndex) % 4) switch
        {
            0 => Bt.Sequence(
                Bt.Condition($"BtCondition_{seed}_{stateIndex}"),
                Bt.Task($"BtTask_{seed}_{stateIndex}")),
            1 => Bt.Selector(
                Bt.Guard(
                    $"BtGuard_{seed}_{stateIndex}",
                    Bt.Timeout(0.1f + stateIndex * 0.01f, Bt.Task($"GuardedTask_{seed}_{stateIndex}")),
                    AbortPolicy.Self),
                Bt.Wait(0.05f + seed * 0.001f)),
            2 => Bt.Parallel(
                ParallelPolicy.RequireOne,
                Bt.Task($"ParallelTask_{seed}_{stateIndex}"),
                Bt.Condition($"ParallelCondition_{seed}_{stateIndex}")),
            _ => Bt.Repeat(
                Bt.Cooldown(0.1f + stateIndex * 0.01f, Bt.Task($"RepeatedTask_{seed}_{stateIndex}")),
                count: 1 + (seed % 3)),
        };
    }

    private static void AssertGraphEqual(BehaviorGraphAsset expected, BehaviorGraphAsset actual)
    {
        var a = expected.Descriptor!;
        var b = actual.Descriptor!;

        Assert.Equal(a.RootRegion, b.RootRegion);
        Assert.Equal(a.RootCompletion, b.RootCompletion);
        Assert.Equal(a.Regions.Count, b.Regions.Count);

        for (var i = 0; i < a.Regions.Count; i++)
        {
            AssertRegionEqual(a.Regions[i], b.Regions[i]);
        }
    }

    private static void AssertRegionEqual(RegionDescriptor a, RegionDescriptor b)
    {
        Assert.Equal(a.Name, b.Name);
        Assert.Equal(a.Kind, b.Kind);
        Assert.Equal(a.InitialState, b.InitialState);

        Assert.Equal(a.States.Count, b.States.Count);
        for (var i = 0; i < a.States.Count; i++)
        {
            var sa = a.States[i];
            var sb = b.States[i];
            Assert.Equal(sa.Name, sb.Name);
            Assert.Equal(sa.OnEnter, sb.OnEnter);
            Assert.Equal(sa.OnUpdate, sb.OnUpdate);
            Assert.Equal(sa.OnExit, sb.OnExit);
            Assert.Equal(sa.Body, sb.Body);
            Assert.Equal(sa.Terminal, sb.Terminal);
        }

        Assert.Equal(a.Transitions.Count, b.Transitions.Count);
        for (var i = 0; i < a.Transitions.Count; i++)
        {
            var ta = a.Transitions[i];
            var tb = b.Transitions[i];
            Assert.Equal(ta.From, tb.From);
            Assert.Equal(ta.To, tb.To);
            Assert.Equal(ta.Priority, tb.Priority);
            Assert.Equal(ta.Delay, tb.Delay);
            Assert.Equal(ta.Condition, tb.Condition);
            Assert.Equal(ta.Guard, tb.Guard);
            Assert.Equal(ta.OnStatus, tb.OnStatus);
        }

        AssertNodeEqual(a.Root, b.Root);
    }

    private static void AssertNodeEqual(BtNode? a, BtNode? b)
    {
        if (a is null || b is null)
        {
            Assert.Null(a);
            Assert.Null(b);
            return;
        }

        Assert.Equal(a.Kind, b.Kind);
        Assert.Equal(a.LeafName, b.LeafName);
        Assert.Equal(a.ParallelPolicy, b.ParallelPolicy);
        Assert.Equal(a.AbortPolicy, b.AbortPolicy);
        Assert.Equal(a.RepeatCount, b.RepeatCount);
        Assert.Equal(a.Seconds, b.Seconds);
        Assert.Equal(a.Children.Count, b.Children.Count);

        for (var i = 0; i < a.Children.Count; i++)
        {
            AssertNodeEqual(a.Children[i], b.Children[i]);
        }
    }
}
