#nullable enable

using Acacia.Engine.Behavior;
using Xunit;
using static Acacia.Engine.Behavior.Bt;

namespace Acacia.Engine.Tests;

/// <summary>Holds until the feedback for its own execution arrives, then succeeds.</summary>
[BehaviorTaskType("test.await-feedback")]
public sealed class AwaitFeedbackTask : BehaviorTask
{
    private bool _answered;

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        TaskFixtureLog.Add(new("tick", context.Execution, _answered ? 1 : 0, context.DeltaTime));
        return _answered ? LayerStatus.Success : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause) =>
        TaskFixtureLog.Add(new("exit", context.Execution, _answered ? 1 : 0, context.DeltaTime, cause));

    protected override void Feedback(BehaviorTaskContext context, uint kind, ulong value) => _answered = true;
}

/// <summary>
/// The settled shape on the managed side: a root Parallel runs a gameplay FSM and a body FSM, and a
/// typed task holds the attack until something ends it.
/// </summary>
public class BehaviorParallelRegionsTests
{
    private const string AttackTask = "test.recording";
    private const uint OutcomeKind = 3;
    private const float Delta = 0.25f;

    private static readonly string[] GameplayStates = { "Grounded", "Airborne", "Attacking" };
    private static readonly string[] BodyStates = { "Locomotion", "Jump", "Land", "Pivot", "TurnInPlace" };

    private static readonly (string From, string To, string When)[] GameplayMoves =
    {
        ("Grounded", "Airborne", "Jumped"),
        ("Airborne", "Grounded", "Landed"),
        ("Grounded", "Attacking", "AttackPressed"),
        ("Attacking", "Grounded", "AttackFinished"),
    };

    private static readonly (string From, string To, string When)[] BodyMoves =
    {
        ("Locomotion", "Jump", "BodyJump"),
        ("Jump", "Land", "BodyLand"),
        ("Land", "Locomotion", "BodyRecover"),
        ("Locomotion", "Pivot", "BodyPivot"),
        ("Pivot", "Locomotion", "BodyPivotDone"),
        ("Locomotion", "TurnInPlace", "BodyTurn"),
        ("TurnInPlace", "Locomotion", "BodyTurnDone"),
    };

    private readonly List<TaskFixtureEvent> _events = TaskFixtureLog.Start();
    private readonly List<string> _trace = new();
    private readonly List<FeedbackEventArgs> _feedback = new();
    private readonly List<float> _taskDeltas = new();
    private readonly HashSet<string> _conditions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, ulong> _executions = new(StringComparer.Ordinal);
    private ManagedBehaviorOracle _oracle = null!;

    private static BehaviorGraphDescriptor Graph(
        RootCompletion completion = RootCompletion.Repeat,
        ParallelPolicy policy = ParallelPolicy.RequireAll,
        BtNode? attack = null)
    {
        var builder = new GraphBuilder { RootCompletion = completion };
        builder.Bt("Root", root: true).Root(Parallel(policy, Run("Gameplay"), Run("Body")));
        AddRegion(builder, "Gameplay", GameplayStates, GameplayMoves, attack)
            .Transition("Attacking", "Grounded", on: LayerStatus.Success);
        AddRegion(builder, "Body", BodyStates, BodyMoves);
        return builder.Build();
    }

    private static GraphBuilder.FsmRegionBuilder AddRegion(
        GraphBuilder builder,
        string region,
        string[] states,
        (string From, string To, string When)[] moves,
        BtNode? attack = null)
    {
        var fsm = builder.Fsm(region, states[0]);
        foreach (string state in states)
        {
            fsm.State(state, onExit: new[] { $"Leave{state}" }, body: $"{state}Tree");
            builder.Bt($"{state}Tree").Root(state == "Attacking"
                ? attack ?? Task(AttackTask, BehaviorTaskConfig.Empty.With("Limit", BehaviorTaskValue.Int(0)))
                : Task($"{state}Task"));
        }

        foreach ((string from, string to, string when) in moves)
        {
            fsm.Transition(from, to, condition: when);
        }

        return fsm;
    }

    /// <summary>Two regions that can only finish by reaching a terminal state.</summary>
    private static BehaviorGraphDescriptor RacingGraph(ParallelPolicy policy)
    {
        var builder = new GraphBuilder { RootCompletion = RootCompletion.Finish };
        builder.Bt("Root", root: true).Root(Parallel(policy, Run("Left"), Run("Right")));
        foreach (string region in new[] { "Left", "Right" })
        {
            var fsm = builder.Fsm(region, "Working");
            fsm.State("Working", body: $"{region}Tree");
            fsm.State("Won", terminal: LayerStatus.Success);
            fsm.State("Lost", terminal: LayerStatus.Failure);
            fsm.Transition("Working", "Won", condition: $"{region}Wins");
            fsm.Transition("Working", "Lost", condition: $"{region}Loses");
            builder.Bt($"{region}Tree").Root(Task($"{region}Task"));
        }

        return builder.Build();
    }

    private LeafTable Leaves()
    {
        var leaves = new LeafTable();
        foreach (string task in new[] { "LeftTask", "RightTask" })
        {
            AddTask(leaves, task);
        }

        foreach (string state in GameplayStates.Concat(BodyStates))
        {
            leaves.Action($"Leave{state}", () => _trace.Add($"exit:Leave{state}"));
            if (state != "Attacking")
            {
                AddTask(leaves, $"{state}Task");
            }
        }

        var conditions = GameplayMoves.Concat(BodyMoves).Select(move => move.When)
            .Concat(new[] { "LeftWins", "LeftLoses", "RightWins", "RightLoses" });
        foreach (string condition in conditions)
        {
            leaves.Condition(condition, () => _conditions.Contains(condition));
        }

        return leaves;
    }

    private void AddTask(LeafTable leaves, string task) => leaves.Task(task, () =>
    {
        _trace.Add($"task:{task}");
        _executions[task] = _oracle.LeafExecution;
        _taskDeltas.Add(_oracle.LeafDeltaTime);
        return LayerStatus.Running;
    });

    private void Start(BehaviorGraphDescriptor? graph = null)
    {
        _oracle = new ManagedBehaviorOracle(graph ?? Graph(), Leaves());
        _oracle.OnTaskExit += (_, e) => _trace.Add($"exited:{e.Task}:{e.Cause}");
        _oracle.OnFeedback += (_, e) => _feedback.Add(e);
    }

    private string[] TakeTrace()
    {
        string[] trace = _trace.ToArray();
        _trace.Clear();
        return trace;
    }

    private string[] Evaluate(params string[] conditions)
    {
        _conditions.UnionWith(conditions);
        _oracle.Tick(Delta);
        _conditions.Clear();
        return TakeTrace();
    }

    /// <summary>Grounded and Locomotion with both tasks running.</summary>
    private void Started()
    {
        Start();
        Evaluate();
        Evaluate();
    }

    private ulong LastAttack() => _events.Last(entry => entry.Hook == "tick").Execution;

    /// <summary>Attacking with its first activation running.</summary>
    private ulong Attacking()
    {
        Started();
        Evaluate("AttackPressed");
        Evaluate();
        return LastAttack();
    }

    /// <summary>Attacking for the second time, with the body in Pivot and both tasks running.</summary>
    private void MidFlight()
    {
        Attacking();
        Evaluate("AttackFinished");
        Evaluate("AttackPressed", "BodyPivot");
        Evaluate();
    }

    private void AssertOneExitPerActivation() => Assert.Equal(
        _events.Where(entry => entry.Hook == "enter").Select(entry => entry.Execution),
        _events.Where(entry => entry.Hook == "exit").Select(entry => entry.Execution));

    private IEnumerable<ulong> DeliveredToTask() =>
        _events.Where(entry => entry.Hook == "feedback").Select(entry => entry.Value);

    [Fact]
    public void BothRegions_EnterTogetherAndEvaluateEveryTime()
    {
        Start();

        Assert.Empty(Evaluate());
        Assert.Equal(new[] { "task:GroundedTask", "task:LocomotionTask" }, Evaluate());
        Assert.Equal(new[] { "task:GroundedTask", "task:LocomotionTask" }, Evaluate());
        Assert.Equal(
            new[] { "Root:bt", "Gameplay:Grounded", "GroundedTree:bt", "Body:Locomotion", "LocomotionTree:bt" },
            _oracle.CaptureSnapshot().ActivePath);
    }

    [Fact]
    public void AGameplayTransition_LeavesTheBodyRunning()
    {
        Started();
        ulong locomotion = _executions["LocomotionTask"];

        Assert.Equal(
            new[] { "task:GroundedTask", "exited:GroundedTask:Preempted", "exit:LeaveGrounded", "task:LocomotionTask" },
            Evaluate("Jumped"));
        Assert.Equal(new[] { "task:AirborneTask", "task:LocomotionTask" }, Evaluate());
        Assert.Equal(locomotion, _executions["LocomotionTask"]);
    }

    [Fact]
    public void ABodyTransition_LeavesTheTypedTaskRunning()
    {
        ulong attack = Attacking();

        Assert.Equal(
            new[] { "task:LocomotionTask", "exited:LocomotionTask:Preempted", "exit:LeaveLocomotion" },
            Evaluate("BodyPivot"));
        Assert.Equal(new[] { "task:PivotTask" }, Evaluate());
        Assert.Equal(new[] { "task:PivotTask", "exited:PivotTask:Preempted", "exit:LeavePivot" }, Evaluate("BodyPivotDone"));
        Evaluate();

        Assert.DoesNotContain(_events, entry => entry.Hook == "exit");
        Assert.Equal(
            new[] { 1, 2, 3, 4, 5 },
            _events.Where(entry => entry.Hook == "tick" && entry.Execution == attack).Select(entry => entry.Ticks));
    }

    [Fact]
    public void BothRegions_CanTransitionInOneEvaluationWithoutAffectingEachOther()
    {
        Started();

        Assert.Equal(
            new[]
            {
                "task:GroundedTask",
                "exited:GroundedTask:Preempted",
                "exit:LeaveGrounded",
                "task:LocomotionTask",
                "exited:LocomotionTask:Preempted",
                "exit:LeaveLocomotion",
            },
            Evaluate("Jumped", "BodyJump"));
        Assert.Equal(new[] { "task:AirborneTask", "task:JumpTask" }, Evaluate());
    }

    [Fact]
    public void AReenteredAttack_IsANewExecutionWithCleanState_AndItsOldFeedbackIsStale()
    {
        ulong first = Attacking();

        Evaluate("AttackFinished");
        Assert.Equal(FeedbackResult.StaleExecution, _oracle.PostFeedback(first, OutcomeKind, 1));
        Evaluate("AttackPressed");
        Evaluate();
        ulong second = LastAttack();

        Assert.NotEqual(first, second);
        Assert.Equal(1, _events.Last(entry => entry.Hook == "tick").Ticks);
        Assert.Equal(FeedbackResult.StaleExecution, _oracle.PostFeedback(first, OutcomeKind, 1));
        Assert.Equal(FeedbackResult.Queued, _oracle.PostFeedback(second, OutcomeKind, 2));
        Evaluate();

        Assert.Equal(new ulong[] { 2 }, DeliveredToTask());
        Assert.Equal(second, _events.Single(entry => entry.Hook == "feedback").Execution);
        Assert.Equal(second, Assert.Single(_feedback).Execution);
    }

    [Fact]
    public void FeedbackQueuedForAnAttackThatEndedFirst_IsDroppedNotDelivered()
    {
        ulong attack = Attacking();
        Assert.Equal(FeedbackResult.Queued, _oracle.PostFeedback(attack, OutcomeKind, 1));

        _oracle.ForceState("Gameplay", "Grounded");
        Evaluate();

        Assert.Empty(DeliveredToTask());
        Assert.Empty(_feedback);
        Assert.Equal(1u, _oracle.DroppedFeedback);
    }

    [Fact]
    public void Feedback_ReachesOnlyTheExecutionItWasPostedFor()
    {
        ulong attack = Attacking();
        ulong locomotion = _executions["LocomotionTask"];

        Assert.Equal(FeedbackResult.Queued, _oracle.PostFeedback(attack, OutcomeKind, 1));
        Assert.Equal(FeedbackResult.Queued, _oracle.PostFeedback(locomotion, OutcomeKind, 2));
        Evaluate();

        Assert.Equal(new ulong[] { 1 }, DeliveredToTask());
        Assert.Equal(
            new[] { (attack, 1UL), (locomotion, 2UL) },
            _feedback.Select(entry => (entry.Execution, entry.Value)));
    }

    [Fact]
    public void AnAttackAnsweredByItsFeedback_LeavesBesideABodyThatKeepsRunning()
    {
        Start(Graph(attack: Task("test.await-feedback", BehaviorTaskConfig.Empty)));
        Evaluate();
        Evaluate();
        ulong locomotion = _executions["LocomotionTask"];
        Evaluate("AttackPressed");
        Assert.Equal(new[] { "task:LocomotionTask" }, Evaluate());
        Assert.Equal(new[] { "task:LocomotionTask" }, Evaluate());
        ulong attack = LastAttack();

        Assert.Equal(FeedbackResult.Queued, _oracle.PostFeedback(attack, OutcomeKind, 1));
        Assert.Equal(
            new[] { "exited:test.await-feedback:Completed", "exit:LeaveAttacking", "task:LocomotionTask" },
            Evaluate());

        Assert.Equal(new[] { 0, 0, 1 }, _events.Where(entry => entry.Hook == "tick").Select(entry => entry.Ticks));
        Assert.Equal((attack, ExitCause.Completed), (_events[^1].Execution, _events[^1].Cause!.Value));
        Assert.Equal(new[] { "task:GroundedTask", "task:LocomotionTask" }, Evaluate());
        Assert.Equal(locomotion, _executions["LocomotionTask"]);
        Assert.Equal(FeedbackResult.StaleExecution, _oracle.PostFeedback(attack, OutcomeKind, 2));
    }

    [Theory]
    [InlineData(ExitCause.Cancelled)]
    [InlineData(ExitCause.Reset)]
    [InlineData(ExitCause.Replaced)]
    public void Teardown_EndsBothRegionsChildFirstWithOneExitPerActivation(ExitCause cause)
    {
        MidFlight();
        ulong attack = LastAttack();

        switch (cause)
        {
            case ExitCause.Cancelled:
                _oracle.Stop();
                break;
            case ExitCause.Reset:
                _oracle.Reset();
                break;
            default:
                _oracle.SwapGraph(Graph());
                break;
        }

        Assert.Equal(
            new[] { $"exited:{AttackTask}:{cause}", "exit:LeaveAttacking", $"exited:PivotTask:{cause}", "exit:LeavePivot" },
            TakeTrace());
        Assert.Equal((attack, cause), (_events[^1].Execution, _events[^1].Cause!.Value));
        AssertOneExitPerActivation();
    }

    [Theory]
    [InlineData(ExitCause.Reset)]
    [InlineData(ExitCause.Replaced)]
    public void AfterRestarting_BothRegionsRunAgainWithNewExecutions(ExitCause cause)
    {
        MidFlight();
        ulong pivot = _executions["PivotTask"];
        ulong attack = LastAttack();

        if (cause == ExitCause.Reset)
        {
            _oracle.Reset();
        }
        else
        {
            _oracle.SwapGraph(Graph());
        }

        TakeTrace();
        Assert.Empty(Evaluate());
        Assert.Equal(new[] { "task:GroundedTask", "task:LocomotionTask" }, Evaluate());
        Assert.True(_executions["GroundedTask"] > Math.Max(pivot, attack));
        Assert.True(_executions["LocomotionTask"] > Math.Max(pivot, attack));
    }

    [Fact]
    public void Stop_LeavesBothRegionsDown()
    {
        MidFlight();

        _oracle.Stop();
        TakeTrace();

        Assert.Equal(ExecutionPhase.Stopped, _oracle.Phase);
        Assert.Throws<InvalidOperationException>(() => _oracle.Tick(Delta));
        Assert.Empty(TakeTrace());
        Assert.Equal(new[] { "Root:bt" }, _oracle.CaptureSnapshot().ActivePath);
    }

    [Fact]
    public void OwnerRelease_EndsTheTypedTaskAndReachesNothingElse()
    {
        MidFlight();
        ulong attack = LastAttack();

        _oracle.ReleaseOwner();

        Assert.Empty(TakeTrace());
        Assert.Equal((attack, ExitCause.OwnerLost), (_events[^1].Execution, _events[^1].Cause!.Value));
        AssertOneExitPerActivation();
    }

    [Fact]
    public void ForcingOneRegion_LeavesTheOtherRunning()
    {
        Started();
        ulong locomotion = _executions["LocomotionTask"];

        _oracle.ForceState("Gameplay", "Airborne");

        Assert.Equal(new[] { "exited:GroundedTask:Preempted", "exit:LeaveGrounded" }, TakeTrace());
        Assert.Equal(new[] { "task:AirborneTask", "task:LocomotionTask" }, Evaluate());
        Assert.Equal(locomotion, _executions["LocomotionTask"]);
    }

    [Fact]
    public void ALowerRateClock_KeepsBothRegionsInStep()
    {
        Start();
        _oracle.ConfigureClock(BehaviorClock.Frame, 4, 0, PausePolicy.Freeze);

        string[] Advance(ulong step, params string[] conditions)
        {
            _conditions.UnionWith(conditions);
            _oracle.Step(BehaviorClock.Frame, step, Delta);
            _conditions.Clear();
            return TakeTrace();
        }

        Assert.Empty(Advance(0));
        foreach (ulong skipped in new ulong[] { 1, 2, 3 })
        {
            Assert.Empty(Advance(skipped));
        }

        Assert.Equal(
            new[]
            {
                "task:GroundedTask",
                "exited:GroundedTask:Preempted",
                "exit:LeaveGrounded",
                "task:LocomotionTask",
                "exited:LocomotionTask:Preempted",
                "exit:LeaveLocomotion",
            },
            Advance(4, "AttackPressed", "BodyPivot"));
        foreach (ulong skipped in new ulong[] { 5, 6, 7 })
        {
            Assert.Empty(Advance(skipped));
        }

        Assert.Equal(new[] { "task:PivotTask" }, Advance(8));

        Assert.Equal(new[] { 1f, 1f, 1f }, _taskDeltas);
        Assert.Equal(1f, _events.Single(entry => entry.Hook == "tick").DeltaTime);
    }

    [Theory]
    [InlineData(ParallelPolicy.RequireAll)]
    [InlineData(ParallelPolicy.RequireOne)]
    public void TwoRegionsThatNeverFinish_KeepAFinishGraphActive(ParallelPolicy policy)
    {
        Start(Graph(RootCompletion.Finish, policy));
        Evaluate();

        for (int evaluation = 0; evaluation < 8; evaluation++)
        {
            Assert.Equal(new[] { "task:GroundedTask", "task:LocomotionTask" }, Evaluate());
        }

        Assert.Equal(ExecutionPhase.Active, _oracle.Phase);
        Assert.Equal(LayerStatus.Running, _oracle.Status);
    }

    [Fact]
    public void RequireAll_FinishesAfterBothRegionsSucceed()
    {
        Start(RacingGraph(ParallelPolicy.RequireAll));
        Evaluate();

        Assert.Equal(new[] { "task:LeftTask", "exited:LeftTask:Preempted", "task:RightTask" }, Evaluate("LeftWins"));
        Assert.Equal(ExecutionPhase.Active, _oracle.Phase);

        Assert.Equal(new[] { "task:RightTask", "exited:RightTask:Preempted" }, Evaluate("RightWins"));
        Assert.Equal(ExecutionPhase.Finished, _oracle.Phase);
        Assert.Equal(LayerStatus.Success, _oracle.Status);
    }

    [Fact]
    public void RequireOne_FinishesOnTheFirstSuccessAndAbortsTheOtherRegion()
    {
        Start(RacingGraph(ParallelPolicy.RequireOne));
        Evaluate();

        Assert.Equal(
            new[] { "task:LeftTask", "exited:LeftTask:Preempted", "task:RightTask", "exited:RightTask:Preempted" },
            Evaluate("LeftWins"));
        Assert.Equal(ExecutionPhase.Finished, _oracle.Phase);
        Assert.Equal(LayerStatus.Success, _oracle.Status);
    }

    [Fact]
    public void RequireAll_FinishesOnTheFirstFailureAndAbortsTheOtherRegion()
    {
        Start(RacingGraph(ParallelPolicy.RequireAll));
        Evaluate();

        Assert.Equal(
            new[] { "task:LeftTask", "exited:LeftTask:Preempted", "task:RightTask", "exited:RightTask:Preempted" },
            Evaluate("LeftLoses"));
        Assert.Equal(ExecutionPhase.Finished, _oracle.Phase);
        Assert.Equal(LayerStatus.Failure, _oracle.Status);
    }
}
