#nullable enable

using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Runs typed tasks through the oracle: what each hook sees, that an activation's state dies with
/// it, that every activation exits once, and that feedback reaches only its own activation.
/// </summary>
public class BehaviorTaskLifecycleTests
{
    private static readonly FeedbackKind OutcomeKind = new(3);

    private readonly List<TaskFixtureEvent> _events = TaskFixtureLog.Start();

    private static BtNode Recording(int limit) =>
        Task("test.recording", BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(limit)));

    private static BehaviorGraphDescriptor Graph(BtNode root)
    {
        var builder = new GraphBuilder();
        builder.Bt("Root", root: true).Root(root);
        return builder.Build();
    }

    private static ManagedBehaviorOracle Oracle(BtNode root) => new(Graph(root), new LeafTable());

    private IEnumerable<string> Hooks() => _events.Select(entry => entry.Hook);

    private IEnumerable<TaskFixtureEvent> Exits() => _events.Where(entry => entry.Hook == "exit");

    private ExecutionId LastExecution() => _events[^1].Execution;

    [Fact]
    public void AnActivation_EntersOnceTicksPerEvaluationAndExitsOnce()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(2));
        var exits = new List<TaskExitEventArgs>();
        oracle.OnTaskExit += (_, e) => exits.Add(e);

        oracle.Tick(0.1f);
        oracle.Tick(0.2f);

        Assert.Equal(new[] { "enter", "tick", "tick", "exit" }, Hooks());
        Assert.Single(_events.Select(entry => entry.Execution).Distinct());
        Assert.Equal(new[] { 0.1f, 0.1f, 0.2f, 0f }, _events.Select(entry => entry.DeltaTime));
        Assert.Equal(ExitCause.Completed, _events[^1].Cause);
        Assert.Equal(_events[0].Execution, Assert.Single(exits).Execution);
    }

    [Fact]
    public void AReenteredNode_GetsANewExecutionAndCleanState()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(2));

        oracle.Tick(0.1f);
        oracle.Tick(0.1f);
        ExecutionId first = LastExecution();
        _events.Clear();
        oracle.Tick(0.1f);

        Assert.Equal(new[] { "enter", "tick" }, Hooks());
        Assert.NotEqual(first, _events[0].Execution);
        Assert.Equal(0, _events[0].Ticks);
        Assert.Equal(1, _events[1].Ticks);
    }

    [Fact]
    public void TwoNodesOfOneTaskType_KeepSeparateState()
    {
        ManagedBehaviorOracle oracle = Oracle(Parallel(ParallelPolicy.RequireAll, Recording(0), Recording(0)));

        oracle.Tick(0.1f);
        oracle.Tick(0.1f);

        Assert.Equal(2, _events.Select(entry => entry.Execution).Distinct().Count());
        Assert.Equal(new[] { 1, 1, 2, 2 }, _events.Where(entry => entry.Hook == "tick").Select(entry => entry.Ticks));
    }

    public static TheoryData<ExitCause> StopCauses() => new() { ExitCause.Cancelled, ExitCause.Disabled };

    [Theory]
    [MemberData(nameof(StopCauses))]
    public void Stopping_ExitsOnceWithTheCause(ExitCause cause)
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        oracle.Tick(0.1f);

        oracle.Stop(cause);
        oracle.Stop(cause);

        Assert.Equal(cause, Assert.Single(Exits()).Cause);
    }

    [Fact]
    public void Resetting_ExitsOnceThenStartsANewActivation()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        oracle.Tick(0.1f);
        ExecutionId first = LastExecution();

        oracle.Reset();
        oracle.Tick(0.1f);

        Assert.Equal(ExitCause.Reset, Assert.Single(Exits()).Cause);
        Assert.Equal(first, Assert.Single(Exits()).Execution);
        Assert.Equal(new[] { "enter", "tick", "exit", "enter", "tick" }, Hooks());
        Assert.NotEqual(first, LastExecution());
    }

    [Fact]
    public void ReplacingTheGraph_ExitsOnce()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        oracle.Tick(0.1f);

        oracle.SwapGraph(Graph(Recording(0)));
        oracle.Tick(0.1f);

        Assert.Equal(ExitCause.Replaced, Assert.Single(Exits()).Cause);
        Assert.Equal(2, Hooks().Count(hook => hook == "enter"));
    }

    [Fact]
    public void LosingTheOwner_ExitsOnceWithoutTheRunnerEvent()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        var runnerExits = new List<TaskExitEventArgs>();
        oracle.OnTaskExit += (_, e) => runnerExits.Add(e);
        oracle.Tick(0.1f);

        oracle.ReleaseOwner();
        oracle.ReleaseOwner();

        Assert.Equal(ExitCause.OwnerLost, Assert.Single(Exits()).Cause);
        Assert.Empty(runnerExits);
    }

    [Fact]
    public void Preemption_ExitsTheBodyTaskOnce()
    {
        var builder = new GraphBuilder();
        var machine = builder.Fsm("Machine", "Busy", root: true);
        machine.State("Busy", body: "Body");
        machine.State("Done");
        builder.Bt("Body").Root(Recording(0));
        machine.Transition("Busy", "Done", condition: "Go");
        var leaves = new LeafTable();
        bool go = false;
        leaves.Condition("Go", () => go);
        var oracle = new ManagedBehaviorOracle(builder.Build(), leaves);
        oracle.Tick(0.1f);
        oracle.Tick(0.1f);

        go = true;
        oracle.Tick(0.1f);

        Assert.Equal(ExitCause.Preempted, Assert.Single(Exits()).Cause);
    }

    [Fact]
    public void AnEnterThatThrows_StillGetsItsOneExit()
    {
        ManagedBehaviorOracle oracle = Oracle(Task("test.enter-throws", BehaviorTaskConfig.Empty));

        Assert.Throws<InvalidOperationException>(() => oracle.Tick(0.1f));
        oracle.Stop();

        Assert.Equal(ExitCause.Cancelled, Assert.Single(Exits()).Cause);
    }

    [Fact]
    public void Feedback_ReachesOnlyItsOwnActivation()
    {
        ManagedBehaviorOracle oracle = Oracle(Parallel(ParallelPolicy.RequireAll, Recording(0), Recording(0)));
        oracle.Tick(0.1f);
        ExecutionId[] executions = _events.Select(entry => entry.Execution).Distinct().ToArray();
        _events.Clear();

        Assert.Equal(FeedbackResult.Queued, oracle.PostFeedback(executions[1], OutcomeKind, 9));
        oracle.Tick(0.1f);

        TaskFixtureEvent feedback = Assert.Single(_events, entry => entry.Hook == "feedback");
        Assert.Equal(executions[1], feedback.Execution);
        Assert.Equal(9ul, feedback.Value);
        Assert.Equal(0f, feedback.DeltaTime);
        Assert.Equal("feedback", _events[0].Hook);
    }

    [Fact]
    public void Feedback_RaisesTheTaskHookBeforeTheRunnerEvent()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        int hookCallsAtEvent = -1;
        oracle.OnFeedback += (_, _) => hookCallsAtEvent = Hooks().Count(hook => hook == "feedback");
        oracle.Tick(0.1f);

        oracle.PostFeedback(LastExecution(), OutcomeKind, 1);
        oracle.Tick(0.1f);

        Assert.Equal(1, hookCallsAtEvent);
    }

    [Fact]
    public void Feedback_ForAnEndedActivation_IsRefused()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(1));
        oracle.Tick(0.1f);
        ExecutionId ended = LastExecution();

        oracle.Tick(0.1f);
        _events.Clear();

        Assert.Equal(FeedbackResult.StaleExecution, oracle.PostFeedback(ended, OutcomeKind, 1));
        oracle.Tick(0.1f);
        Assert.DoesNotContain("feedback", Hooks());
    }

    [Fact]
    public void Feedback_QueuedBeforeTheActivationEnded_IsDropped()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(0));
        oracle.Tick(0.1f);
        oracle.PostFeedback(LastExecution(), OutcomeKind, 1);

        oracle.Reset();
        oracle.Tick(0.1f);

        Assert.DoesNotContain("feedback", Hooks());
        Assert.Equal(1u, oracle.DroppedFeedback);
    }

    [Fact]
    public void TheContext_CarriesTheOwnerAndTheBlackboardAcrossActivations()
    {
        var owner = new Entity(42);
        var oracle = new ManagedBehaviorOracle(Graph(Recording(1)), new LeafTable()) { Owner = owner };

        oracle.Tick(0.1f);
        oracle.Tick(0.1f);

        Assert.Equal(owner, oracle.Blackboard.GetOrDefault<Entity>(RecordingTask.OwnerKey));
        Assert.Equal(2, oracle.Blackboard.GetOrDefault(RecordingTask.EntriesKey, 0));
    }

    [Fact]
    public void Authored_ValuesAndDeclaredDefaults_ReachTheTask()
    {
        AssetId graph = AssetId.New();
        DataBridge.CacheManaged(graph, new BehaviorGraphAsset(Graph(Task("X"))));
        ManagedBehaviorOracle oracle = Oracle(
            Task(
                "test.recording",
                BehaviorTaskConfig
                    .Empty.With("Limit", BehaviorTaskValue.Int(5))
                    .With("Label", BehaviorTaskValue.String("custom"))
                    .With("Mode", BehaviorTaskValue.Choice("Slow"))
                    .With("Slot", BehaviorTaskValue.Identifier(9))
                    .With("Graph", BehaviorTaskValue.AssetRef(graph))
            )
        );

        oracle.Tick(0.1f);

        RecordingTaskConfig config = oracle.Blackboard.GetOrDefault<RecordingTaskConfig>(RecordingTask.ConfigKey);
        Assert.Equal(
            new RecordingTaskConfig(
                5,
                "custom",
                1.5f,
                true,
                TaskFixtureMode.Slow,
                new TaskFixtureSlot(9),
                new AssetRef<BehaviorGraphAsset>(graph)
            ),
            config
        );
    }

    [Fact]
    public void Omitted_OptionalValues_DecodeToTheirDefaults()
    {
        ManagedBehaviorOracle oracle = Oracle(Recording(1));

        oracle.Tick(0.1f);

        Assert.Equal(
            new RecordingTaskConfig(1),
            oracle.Blackboard.GetOrDefault<RecordingTaskConfig>(RecordingTask.ConfigKey)
        );
    }

    [Fact]
    public void ABadConfiguration_FailsBeforeTheGraphRuns()
    {
        Assert.Throws<BehaviorContractException>(() => Oracle(Task("test.recording", BehaviorTaskConfig.Empty)));

        Assert.Empty(_events);
    }

    [Fact]
    public void AValuelessTaskType_Runs()
    {
        ManagedBehaviorOracle oracle = Oracle(Sequence(Task("test.bare", BehaviorTaskConfig.Empty), Recording(0)));

        oracle.Tick(0.1f);

        Assert.Equal(new[] { "enter", "tick" }, Hooks());
    }

    [Fact]
    public void AMethodLeaf_AndATaskType_RunInOneGraph()
    {
        var leaves = new LeafTable();
        int methodCalls = 0;
        leaves.Task("Method", () =>
        {
            methodCalls++;
            return LayerStatus.Success;
        });
        var oracle = new ManagedBehaviorOracle(Graph(Sequence(Task("Method"), Recording(0))), leaves);

        oracle.Tick(0.1f);

        Assert.Equal(1, methodCalls);
        Assert.Equal(new[] { "enter", "tick" }, Hooks());
    }
}
