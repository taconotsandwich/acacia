using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

public class BehaviorApiValidationTests
{
    [Fact]
    public void Blackboard_RejectsEmptyKeys()
    {
        var blackboard = new Blackboard();

        Assert.Throws<ArgumentException>(() => blackboard.Set(" ", 1));
        Assert.Throws<ArgumentException>(() => blackboard.TryGet<int>(" ", out _));
        Assert.Throws<ArgumentException>(() => blackboard.Has(" "));
        Assert.Throws<ArgumentException>(() => blackboard.Remove(" "));
    }

    [Fact]
    public void LeafTable_RejectsEmptyNamesAndUndefinedKinds()
    {
        var leaves = new LeafTable();

        Assert.Throws<ArgumentException>(() => leaves.Condition(" ", () => true));
        Assert.Throws<ArgumentException>(() => leaves.Task(" ", () => LayerStatus.Success));
        Assert.Throws<ArgumentException>(() => leaves.Action(" ", () => { }));
        Assert.Throws<ArgumentOutOfRangeException>(() => leaves.Contains("Known", (LeafKind)99));
    }

    [Fact]
    public void Descriptors_CopyListsAndRejectInvalidValues()
    {
        string[] enter = { "Enter" };
        var state = new StateDescriptor("Idle", onEnter: enter);
        enter[0] = "Changed";
        Assert.Equal("Enter", state.OnEnter[0]);

        Assert.Throws<ArgumentException>(() => new StateDescriptor(" "));
        Assert.Throws<ArgumentOutOfRangeException>(() => new StateDescriptor("Idle", terminal: (LayerStatus)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => new TransitionDescriptor("Idle", "Run", delay: float.NaN));
        Assert.Throws<ArgumentException>(() =>
            new TransitionDescriptor("Idle", "Run", condition: "Ready", onStatus: LayerStatus.Success)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => new RegionDescriptor("Root", (RegionKind)99));
    }

    [Fact]
    public void GraphBuilderAndBtDsl_RejectMalformedValues()
    {
        Assert.Throws<ArgumentException>(() => new GraphBuilder().Fsm(" ", "Idle"));
        Assert.Throws<ArgumentException>(() =>
        {
            var builder = new GraphBuilder();
            builder.Fsm("Root", "Idle");
            builder.Bt("Root");
        });
        Assert.Throws<ArgumentException>(() => new GraphBuilder().Fsm("Root", "Idle").State("Idle", body: " "));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new GraphBuilder().Fsm("Root", "Idle").Transition("Idle", "Run", delay: float.NaN)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() => Wait(float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => Parallel((ParallelPolicy)99, Wait(0f)));
        Assert.Throws<ArgumentOutOfRangeException>(() => Guard("Ready", Wait(0f), (AbortPolicy)99));
        Assert.Throws<ArgumentOutOfRangeException>(() => Repeat(Wait(0f), 0));
        Assert.Throws<ArgumentException>(() => Task(" "));
    }

    [Fact]
    public void BehaviorGraphDescriptor_RejectsMalformedTopologyAtConstruction()
    {
        Assert.Throws<ArgumentNullException>(() => new BehaviorGraphDescriptor("Root", null!));
        Assert.Throws<ArgumentException>(() =>
            new BehaviorGraphDescriptor(
                "Root",
                new[]
                {
                    new RegionDescriptor(
                        "Root",
                        RegionKind.Fsm,
                        initialState: "Missing",
                        states: new[] { new StateDescriptor("Idle") }
                    ),
                }
            )
        );
    }

    [Fact]
    public void ManagedBehaviorOracle_RejectsInvalidDeltaTimeAndTaskStatus()
    {
        var leaves = new LeafTable();
        leaves.Task("Bad", () => (LayerStatus)99);

        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(Task("Bad"));
        var runner = new ManagedBehaviorOracle(builder.Build(), leaves);

        Assert.Throws<ArgumentOutOfRangeException>(() => runner.Tick(float.NaN));
        Assert.Throws<ArgumentOutOfRangeException>(() => runner.Tick(0.016f));
    }

    [Fact]
    public void BehaviorGraphAsset_RejectsInvalidTargetBrainMetadata()
    {
        var asset = new BehaviorGraphAsset();

        Assert.Throws<ArgumentException>(() => asset.TargetBrain = " ");
    }

    [Fact]
    public void BehaviorSnapshot_RejectsInvalidDebugValues()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            new BtNodeStatus("Root/0", (BtNodeKind)99, LayerStatus.Running)
        );
        Assert.Throws<ArgumentException>(() => new ActiveDelayTimer("Root", "Idle", " ", 0f, 1f));
        Assert.Throws<ArgumentNullException>(() =>
            new BehaviorSnapshot(
                null,
                null,
                LayerStatus.Running,
                null!,
                Array.Empty<BtNodeStatus>(),
                Array.Empty<ActiveDelayTimer>()
            )
        );
    }

    [Fact]
    public void AgentBrain_RejectsTargetBrainMismatchEvenWhenLeavesMatch()
    {
        var patrolGraph = PatrolBrain.BuildGraph();
        var wrongTarget = new BehaviorGraphAsset(patrolGraph.Descriptor!, targetBrain: typeof(EnemyBrain).FullName);
        var brain = BrainTestHarness.CreateBrain<PatrolBrain>();

        var ex = Assert.Throws<InvalidOperationException>(() => BrainTestHarness.BindAndValidate(brain, wrongTarget));
        Assert.Contains("authored for", ex.Message);
    }
}
