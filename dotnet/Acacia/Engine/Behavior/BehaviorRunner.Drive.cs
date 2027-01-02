#nullable enable

using System.Runtime.ExceptionServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

internal sealed partial class BehaviorRunner
{
    private const byte YieldLeaf = 0;
    private const byte YieldStateChanged = 1;
    private const byte YieldTaskExited = 2;
    private const byte YieldComplete = 3;
    private const byte YieldFeedback = 4;

    // Exit callbacks are notifications: a failure waits here until the native teardown has finished.
    private List<Exception>? _exitFailures;

    private void Drive(FfiBehaviorYield next, BehaviorGraphBinding? candidate = null)
    {
        if (_driving)
        {
            throw new AgentBrainException(
                AgentBrainError.Dispatching,
                "A behavior runner is already dispatching a native continuation."
            );
        }

        _driving = true;
        try
        {
            DriveToCompletion(next, candidate);
        }
        catch (Exception failure)
        {
            CancelSuspensionNoThrow();
            if (_exitFailures is null)
            {
                throw;
            }

            _exitFailures.Add(failure);
        }
        finally
        {
            _leafJustEntered = false;
            _leafExecution = default;
            _leafDeltaTime = 0f;
            _driving = false;
        }

        RethrowExitFailures();
    }

    private void DriveToCompletion(FfiBehaviorYield next, BehaviorGraphBinding? candidate)
    {
        while (true)
        {
            ValidateYieldPadding(next);
            BehaviorGraphBinding binding = ResolveYieldBinding(next.GraphRevision, candidate);
            _leafExecution = next.Kind == YieldLeaf ? new ExecutionId(next.Execution) : default;
            _leafDeltaTime = next.Kind == YieldLeaf ? next.DeltaTime : 0f;
            switch (next.Kind)
            {
                case YieldLeaf:
                    next = DispatchLeaf(binding, next);
                    break;
                case YieldStateChanged:
                    DispatchStateChanged(binding, next);
                    next = ContinueEventNative();
                    break;
                case YieldTaskExited:
                    DispatchTaskExited(binding, next);
                    next = ContinueEventNative();
                    break;
                case YieldFeedback:
                    var execution = new ExecutionId(next.Execution);
                    var kind = new FeedbackKind(next.OutcomeKind);
                    _activations.Feedback(TaskContext(execution, deltaTime: 0f), kind, next.OutcomeValue);
                    OnFeedback?.Invoke(this, new FeedbackEventArgs(execution, kind, next.OutcomeValue));
                    next = ContinueEventNative();
                    break;
                case YieldComplete:
                    _status = ReadStatus(next.Status, "completion");
                    return;
                default:
                    throw new InvalidOperationException($"Native behavior reported unknown yield kind {next.Kind}.");
            }
        }
    }

    private void RethrowExitFailures()
    {
        List<Exception>? failures = _exitFailures;
        _exitFailures = null;
        if (failures is null)
        {
            return;
        }

        if (failures.Count == 1)
        {
            ExceptionDispatchInfo.Capture(failures[0]).Throw();
        }

        throw new AggregateException("Behavior exit callbacks failed.", failures);
    }

    private BehaviorGraphBinding ResolveYieldBinding(ulong graphRevision, BehaviorGraphBinding? candidate)
    {
        if (graphRevision == _active.Revision)
        {
            return _active;
        }

        if (candidate is not null && graphRevision == candidate.Revision)
        {
            _active = candidate;
            _leafTable = candidate.SourceLeaves;
            return candidate;
        }

        throw new InvalidOperationException(
            $"Native behavior yielded graph revision {graphRevision}, but managed mappings only "
                + $"cover active revision {_active.Revision}"
                + (candidate is null ? "." : $" and candidate revision {candidate.Revision}.")
        );
    }

    private FfiBehaviorYield DispatchLeaf(BehaviorGraphBinding binding, FfiBehaviorYield request)
    {
        BehaviorLeafBinding leaf = binding.GetLeaf(request.LeafIndex, request.LeafKind);
        _ = ReadBool(request.JustEntered, "leaf just-entered flag");
        bool exitAction = ReadBool(request.ExitAction, "leaf exit-action flag");
        return leaf.Requirement.Kind switch
        {
            LeafKind.Condition => ResumeConditionNative(InvokeCondition(leaf)),
            LeafKind.Task => ResumeTaskNative(InvokeTask(leaf, request.JustEntered != 0)),
            LeafKind.Action when exitAction => ResumeExitAction(leaf),
            LeafKind.Action => ResumeAction(leaf),
            _ => throw new InvalidOperationException(
                $"Managed leaf ordinal {request.LeafIndex} has unknown kind {leaf.Requirement.Kind}."
            ),
        };
    }

    private static bool InvokeCondition(BehaviorLeafBinding leaf)
    {
        Func<bool> condition = leaf.Condition
            ?? throw new InvalidOperationException($"Condition leaf '{leaf.Requirement.Name}' has no bound delegate.");
        return condition();
    }

    private LayerStatus InvokeTask(BehaviorLeafBinding leaf, bool justEntered)
    {
        _leafJustEntered = justEntered;
        try
        {
            LayerStatus result = leaf.TaskFactory is { } factory
                ? _activations.Tick(factory, TaskContext(_leafExecution, _leafDeltaTime))
                : RequireTask(leaf)();
            BehaviorGuards.RequireLayerStatus(result, "taskResult");
            return result;
        }
        finally
        {
            _leafJustEntered = false;
        }
    }

    private static Func<LayerStatus> RequireTask(BehaviorLeafBinding leaf) =>
        leaf.Task ?? throw new InvalidOperationException($"Task leaf '{leaf.Requirement.Name}' has no bound delegate.");

    private BehaviorTaskContext TaskContext(ExecutionId execution, float deltaTime) =>
        new(_owner.Entity, execution, deltaTime, _blackboard);

    private void ExitActivations(ExitCause cause) =>
        _activations.ExitAll(
            cause,
            execution => TaskContext(execution, deltaTime: 0f),
            failure => (_exitFailures ??= new List<Exception>()).Add(failure)
        );

    private FfiBehaviorYield ResumeAction(BehaviorLeafBinding leaf)
    {
        RequireAction(leaf)();
        return ResumeActionNative();
    }

    private FfiBehaviorYield ResumeExitAction(BehaviorLeafBinding leaf)
    {
        Action action = RequireAction(leaf);
        try
        {
            action();
        }
        catch (Exception failure)
        {
            (_exitFailures ??= new List<Exception>()).Add(failure);
        }

        return ResumeActionNative();
    }

    private static Action RequireAction(BehaviorLeafBinding leaf) =>
        leaf.Action
        ?? throw new InvalidOperationException($"Action leaf '{leaf.Requirement.Name}' has no bound delegate.");

    private void DispatchStateChanged(BehaviorGraphBinding binding, FfiBehaviorYield change)
    {
        RegionDescriptor region = binding.GetRegion(change.RegionIndex);
        string? from =
            change.FromState == -1 ? null : BehaviorGraphBinding.GetState(region, change.FromState, "source");
        if (change.ToState > int.MaxValue)
        {
            throw new InvalidOperationException(
                $"Native behavior destination state index {change.ToState} is too large."
            );
        }

        string to = BehaviorGraphBinding.GetState(region, (int)change.ToState, "destination");
        bool forced = ReadBool(change.Forced, "forced-state flag");
        OnStateChanged?.Invoke(
            this,
            new StateChangedEventArgs(region.Name, from, to, change.Priority, forced, new ExecutionId(change.Execution))
        );
    }

    private void DispatchTaskExited(BehaviorGraphBinding binding, FfiBehaviorYield exit)
    {
        BehaviorLeafBinding leaf = binding.GetLeaf(exit.LeafIndex, exit.LeafKind);
        var execution = new ExecutionId(exit.Execution);
        var args = new TaskExitEventArgs(
            leaf.Requirement.Name,
            execution,
            ReadStatus(exit.Status, "task exit"),
            ReadExitCause(exit.Cause),
            binding.Revision
        );
        try
        {
            _activations.Exit(TaskContext(execution, deltaTime: 0f), args.Cause);
        }
        catch (Exception failure)
        {
            (_exitFailures ??= new List<Exception>()).Add(failure);
        }

        try
        {
            OnTaskExit?.Invoke(this, args);
        }
        catch (Exception failure)
        {
            (_exitFailures ??= new List<Exception>()).Add(failure);
        }
    }

    private static void ValidateYieldPadding(FfiBehaviorYield value)
    {
        if (value.Reserved0 != 0)
        {
            throw new InvalidOperationException("Native behavior yield contained non-zero reserved bytes.");
        }
    }
}
