using Acacia.Engine.Behavior;
using Acacia.Engine.CompilerServices;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>
/// Runs clock ownership and the feedback queue through the oracle, mirroring the native tests:
/// who may advance an execution, tick rates, pause policies, and when outcomes are delivered.
/// </summary>
public class BehaviorClockAndFeedbackTests
{
    private static readonly FeedbackKind OutcomeKind = new(7);

    private sealed class Harness
    {
        public readonly List<string> Trace = new();
        public readonly List<float> TaskDeltas = new();
        public readonly ManagedBehaviorOracle Oracle;
        public ExecutionId Execution;
        public LayerStatus Result = LayerStatus.Running;
        public Action? DuringTask;

        public Harness()
        {
            var leaves = new LeafTable();
            ManagedBehaviorOracle? oracle = null;
            leaves.Task("Hold", () =>
            {
                Trace.Add("hold");
                Execution = oracle!.LeafExecution;
                TaskDeltas.Add(oracle.LeafDeltaTime);
                DuringTask?.Invoke();
                return Result;
            });
            Oracle = oracle = new ManagedBehaviorOracle(Graph(), leaves);
            Oracle.OnFeedback += (_, e) => Trace.Add($"feedback:{e.Kind}:{e.Value}");
        }

        public static BehaviorGraphDescriptor Graph()
        {
            var builder = new GraphBuilder();
            builder.Bt("Root", root: true).Root(Task("Hold"));
            return builder.Build();
        }

        public FeedbackResult Post(ulong value) => Oracle.PostFeedback(Execution, OutcomeKind, value);

        public List<string> TakeTrace()
        {
            var taken = new List<string>(Trace);
            Trace.Clear();
            return taken;
        }
    }

    private static Harness Running()
    {
        var harness = new Harness();
        harness.Oracle.Tick(0.25f);
        harness.TakeTrace();
        return harness;
    }

    private static Harness FrameDriven(
        uint tickInterval = 1,
        uint tickPhase = 0,
        PausePolicy policy = PausePolicy.Freeze
    )
    {
        var harness = new Harness();
        harness.Oracle.ConfigureClock(BehaviorClock.Frame, tickInterval, tickPhase, policy);
        return harness;
    }

    [Fact]
    public void ManualExecution_RefusesAutomaticTicksAndCountsThem()
    {
        var harness = new Harness();

        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f));
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Manual, 1, 0.25f));

        Assert.Equal(2u, harness.Oracle.RejectedTicks);
        Assert.Empty(harness.Trace);
        harness.Oracle.Tick(0.25f);
        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "hold", "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void AutomaticExecution_RefusesEveryOtherSourceWithoutEvaluating()
    {
        var harness = FrameDriven();

        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Tick(0.25f));
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Fixed, 1, 0.25f));

        Assert.Equal(2u, harness.Oracle.RejectedTicks);
        Assert.Empty(harness.Trace);
        harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f);
        Assert.Equal(new[] { 0.25f }, harness.TaskDeltas);
    }

    [Fact]
    public void OneStep_AdvancesAtMostOnce()
    {
        var harness = FrameDriven();
        harness.Oracle.Step(BehaviorClock.Frame, 5, 0.25f);
        harness.TakeTrace();

        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 5, 0.25f));
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 4, 0.25f));

        Assert.Equal(2u, harness.Oracle.RejectedTicks);
        Assert.Empty(harness.Trace);
        harness.Oracle.Step(BehaviorClock.Frame, 6, 0.25f);
        Assert.Equal(new[] { "hold" }, harness.TakeTrace());
    }

    [Theory]
    [InlineData(1u, new ulong[] { 3, 7, 11 })]
    [InlineData(0u, new ulong[] { 0, 4, 8 })]
    public void LowerRate_EvaluatesOnItsPhase(uint phase, ulong[] expected)
    {
        var harness = FrameDriven(4, phase);
        var evaluated = new List<ulong>();
        for (ulong step = 0; step < 12; step++)
        {
            harness.Oracle.Step(BehaviorClock.Frame, step, 0.25f);
            if (harness.TakeTrace().Count > 0)
            {
                evaluated.Add(step);
            }
        }

        Assert.Equal(expected, evaluated);
    }

    [Fact]
    public void LowerRate_EvaluationCoversTheTimeItSkipped()
    {
        var harness = FrameDriven(4, 1);
        for (ulong step = 0; step < 8; step++)
        {
            harness.Oracle.Step(BehaviorClock.Frame, step, 0.25f);
        }

        Assert.Equal(new[] { 1f, 1f }, harness.TaskDeltas);
        Assert.Equal(0f, harness.Oracle.LeafDeltaTime);
    }

    [Theory]
    [InlineData(PausePolicy.Freeze, 0.25f)]
    [InlineData(PausePolicy.CatchUp, 1.25f)]
    public void PausePolicy_DecidesWhatPausedTimeIsWorth(PausePolicy policy, float firstDeltaAfterResume)
    {
        var harness = FrameDriven(policy: policy);
        harness.Oracle.Step(BehaviorClock.Frame, 0, 0.25f);
        harness.Oracle.Pause();
        for (ulong step = 1; step < 5; step++)
        {
            harness.Oracle.Step(BehaviorClock.Frame, step, 0.25f);
        }

        Assert.Single(harness.TaskDeltas);
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 4, 0.25f));

        harness.Oracle.Resume();
        harness.Oracle.Step(BehaviorClock.Frame, 5, 0.25f);
        Assert.Equal(firstDeltaAfterResume, harness.TaskDeltas[^1]);
    }

    [Fact]
    public void RestartAndReplacement_KeepTheClockButNotItsBankedTime()
    {
        var harness = FrameDriven(4, 1, PausePolicy.CatchUp);
        harness.Oracle.Step(BehaviorClock.Frame, 0, 0.25f);
        harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f);

        harness.Oracle.Reset();
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f));
        harness.Oracle.Step(BehaviorClock.Frame, 2, 0.25f);
        harness.Oracle.Step(BehaviorClock.Frame, 3, 0.25f);
        Assert.Equal(new[] { 0.5f }, harness.TaskDeltas);

        harness.Oracle.Step(BehaviorClock.Frame, 4, 0.25f);
        harness.Oracle.SwapGraph(Harness.Graph());
        Assert.Equal(BehaviorClock.Frame, harness.Oracle.Clock);
        Assert.Equal(4u, harness.Oracle.TickInterval);
        Assert.Equal(1u, harness.Oracle.TickPhase);
        Assert.Equal(PausePolicy.CatchUp, harness.Oracle.PausePolicy);
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 4, 0.25f));
        for (ulong step = 5; step < 8; step++)
        {
            harness.Oracle.Step(BehaviorClock.Frame, step, 0.25f);
        }

        Assert.Equal(new[] { 0.5f, 0.75f }, harness.TaskDeltas);
    }

    [Fact]
    public void ClockConfiguration_RefusesImpossibleRates()
    {
        var oracle = new Harness().Oracle;

        Assert.Throws<ArgumentOutOfRangeException>(() => oracle.ConfigureClock(BehaviorClock.Frame, 0));
        Assert.Throws<ArgumentOutOfRangeException>(() => oracle.ConfigureClock(BehaviorClock.Frame, 4, 4));
        Assert.Throws<ArgumentOutOfRangeException>(() => oracle.ConfigureClock(BehaviorClock.Manual, 2));
        Assert.Throws<ArgumentOutOfRangeException>(() => oracle.ConfigureClock((BehaviorClock)9));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            oracle.ConfigureClock(BehaviorClock.Frame, 1, 0, (PausePolicy)9)
        );
        Assert.Equal(BehaviorClock.Manual, oracle.Clock);
    }

    [Fact]
    public void OnlyChangingTheClock_ClearsItsStepGuardAndBankedTime()
    {
        var harness = FrameDriven(2);
        harness.Oracle.Step(BehaviorClock.Frame, 4, 0.25f);
        harness.Oracle.Step(BehaviorClock.Frame, 5, 0.25f);

        harness.Oracle.ConfigureClock(BehaviorClock.Frame, 3, 1);
        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 5, 0.25f));
        harness.Oracle.Step(BehaviorClock.Frame, 8, 0.25f);
        Assert.Equal(new[] { 0.25f, 0.5f }, harness.TaskDeltas);

        harness.Oracle.Step(BehaviorClock.Frame, 9, 0.25f);
        harness.Oracle.ConfigureClock(BehaviorClock.Fixed);
        harness.Oracle.Step(BehaviorClock.Fixed, 1, 0.25f);
        Assert.Equal(new[] { 0.25f, 0.5f, 0.25f }, harness.TaskDeltas);
    }

    [Fact]
    public void StoppedExecution_IsNotARefusedTick()
    {
        var harness = FrameDriven();
        harness.Oracle.Step(BehaviorClock.Frame, 0, 0.25f);
        harness.Oracle.Stop();

        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f));
        Assert.Equal(0u, harness.Oracle.RejectedTicks);
    }

    [Fact]
    public void Outcomes_ArriveInOrderBeforeTheNextEvaluation()
    {
        var harness = Running();
        Assert.Equal(FeedbackResult.Queued, harness.Post(1));
        Assert.Equal(FeedbackResult.Queued, harness.Post(2));
        Assert.Empty(harness.Trace);

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "feedback:7:1", "feedback:7:2", "hold" }, harness.TakeTrace());

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void PostingFromALeaf_WaitsForALaterEvaluation()
    {
        var harness = Running();
        harness.DuringTask = () =>
        {
            harness.DuringTask = null;
            harness.Post(1);
        };

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "hold" }, harness.TakeTrace());

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "feedback:7:1", "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void PostingDuringDelivery_WaitsForTheNextEvaluation()
    {
        var harness = Running();
        harness.Oracle.OnFeedback += (_, e) =>
        {
            if (e.Value == 1)
            {
                harness.Post(2);
            }
        };
        harness.Post(1);

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "feedback:7:1", "hold" }, harness.TakeTrace());

        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "feedback:7:2", "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void OutcomesForEndedOrUnknownActivations_AreRefused()
    {
        var harness = Running();
        Assert.Equal(FeedbackResult.StaleExecution, harness.Oracle.PostFeedback(new ExecutionId(9999), OutcomeKind, 1));

        ExecutionId running = harness.Execution;
        harness.Oracle.Reset();
        Assert.Equal(FeedbackResult.StaleExecution, harness.Oracle.PostFeedback(running, OutcomeKind, 1));

        harness.Oracle.Tick(0.25f);
        running = harness.Execution;
        harness.Result = LayerStatus.Success;
        harness.Oracle.Tick(0.25f);
        Assert.Equal(FeedbackResult.StaleExecution, harness.Oracle.PostFeedback(running, OutcomeKind, 1));

        harness.Result = LayerStatus.Running;
        harness.Oracle.Tick(0.25f);
        running = harness.Execution;
        harness.Oracle.SwapGraph(Harness.Graph());
        Assert.Equal(FeedbackResult.StaleExecution, harness.Oracle.PostFeedback(running, OutcomeKind, 1));

        harness.Oracle.Tick(0.25f);
        running = harness.Execution;
        Assert.Equal(FeedbackResult.Queued, harness.Oracle.PostFeedback(running, OutcomeKind, 1));
        harness.Oracle.Stop();
        Assert.Equal(FeedbackResult.StaleExecution, harness.Oracle.PostFeedback(running, OutcomeKind, 1));
    }

    [Fact]
    public void AnOutcome_IsDroppedWhenItsActivationEndsBeforeDelivery()
    {
        var harness = Running();
        harness.Post(1);

        harness.Oracle.Reset();
        harness.Oracle.Tick(0.25f);

        Assert.Equal(new[] { "hold" }, harness.TakeTrace());
        Assert.Equal(1u, harness.Oracle.DroppedFeedback);
    }

    [Fact]
    public void Queue_RefusesOutcomesPastItsCapacityUntilItDrains()
    {
        var harness = Running();
        for (int value = 0; value < ManagedBehaviorOracle.FeedbackCapacity; value++)
        {
            Assert.Equal(FeedbackResult.Queued, harness.Post((ulong)value));
        }

        Assert.Equal(FeedbackResult.QueueFull, harness.Post(99));

        harness.Oracle.Tick(0.25f);
        Assert.Equal(ManagedBehaviorOracle.FeedbackCapacity + 1, harness.TakeTrace().Count);
        Assert.Equal(FeedbackResult.Queued, harness.Post(99));
    }

    [Fact]
    public void PausedExecution_HoldsItsOutcomesUntilItResumes()
    {
        var harness = Running();
        harness.Oracle.Pause();
        harness.Post(1);

        harness.Oracle.Tick(0.25f);
        Assert.Empty(harness.Trace);

        harness.Oracle.Resume();
        harness.Oracle.Tick(0.25f);
        Assert.Equal(new[] { "feedback:7:1", "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void LowerRate_DeliversOnlyWhenItEvaluates()
    {
        var harness = FrameDriven(2);
        harness.Oracle.Step(BehaviorClock.Frame, 0, 0.25f);
        harness.TakeTrace();
        harness.Post(1);

        harness.Oracle.Step(BehaviorClock.Frame, 1, 0.25f);
        Assert.Empty(harness.Trace);

        harness.Oracle.Step(BehaviorClock.Frame, 2, 0.25f);
        Assert.Equal(new[] { "feedback:7:1", "hold" }, harness.TakeTrace());
    }

    [Fact]
    public void ThrowingHandler_KeepsTheRestAndTheTimeItWasGoingToCover()
    {
        var harness = Running();
        harness.Oracle.OnFeedback += (_, e) =>
        {
            if (e.Value == 1)
            {
                throw new InvalidOperationException("feedback failed");
            }
        };
        harness.Post(1);
        harness.Post(2);

        Assert.Throws<InvalidOperationException>(() => harness.Oracle.Tick(0.25f));
        Assert.Equal(new[] { "feedback:7:1" }, harness.TakeTrace());

        harness.Oracle.Tick(0.5f);
        Assert.Equal(new[] { "feedback:7:2", "hold" }, harness.TakeTrace());
        Assert.Equal(0.75f, harness.TaskDeltas[^1]);
    }

    [Fact]
    public void StateActivation_AcceptsOutcomesUntilItEnds()
    {
        var builder = new GraphBuilder();
        var root = builder.Fsm("M", "A", root: true);
        root.State("A");
        root.State("B");
        var oracle = new ManagedBehaviorOracle(builder.Build(), new LeafTable());
        var entered = new List<ExecutionId>();
        oracle.OnStateChanged += (_, e) => entered.Add(e.Execution);

        oracle.Tick(0.25f);
        ExecutionId first = entered[^1];
        Assert.Equal(FeedbackResult.Queued, oracle.PostFeedback(first, OutcomeKind, 1));

        oracle.ForceState("B");
        Assert.Equal(FeedbackResult.StaleExecution, oracle.PostFeedback(first, OutcomeKind, 2));
        Assert.Equal(FeedbackResult.Queued, oracle.PostFeedback(entered[^1], OutcomeKind, 3));
        Assert.NotEqual(first, entered[^1]);
    }
}
