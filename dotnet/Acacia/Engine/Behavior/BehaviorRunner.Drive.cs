#nullable enable

using System;

namespace Acacia.Engine.Behavior;

public sealed partial class BehaviorRunner
{
    private const byte YieldLeaf = 0;
    private const byte YieldStateChanged = 1;
    private const byte YieldLeafAborted = 2;
    private const byte YieldComplete = 3;

    private void Drive(FfiBehaviorYield next, BehaviorGraphBinding? candidate = null)
    {
        if (_driving)
        {
            throw new InvalidOperationException(
                "A behavior runner is already dispatching a native continuation.");
        }

        _driving = true;
        try
        {
            while (true)
            {
                ValidateYieldPadding(next);
                BehaviorGraphBinding binding = ResolveYieldBinding(next.GraphRevision, candidate);
                switch (next.Kind)
                {
                    case YieldLeaf:
                        next = DispatchLeaf(binding, next);
                        break;
                    case YieldStateChanged:
                        DispatchStateChanged(binding, next);
                        next = ContinueEventNative();
                        break;
                    case YieldLeafAborted:
                        DispatchLeafAborted(binding, next);
                        next = ContinueEventNative();
                        break;
                    case YieldComplete:
                        _status = ReadStatus(next.Status, "completion");
                        return;
                    default:
                        throw new InvalidOperationException(
                            $"Native behavior reported unknown yield kind {next.Kind}.");
                }
            }
        }
        catch
        {
            CancelSuspensionNoThrow();
            throw;
        }
        finally
        {
            _leafJustEntered = false;
            _driving = false;
        }
    }

    private BehaviorGraphBinding ResolveYieldBinding(
        ulong graphRevision,
        BehaviorGraphBinding? candidate)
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
            $"Native behavior yielded graph revision {graphRevision}, but managed mappings only " +
            $"cover active revision {_active.Revision}" +
            (candidate is null ? "." : $" and candidate revision {candidate.Revision}."));
    }

    private FfiBehaviorYield DispatchLeaf(
        BehaviorGraphBinding binding,
        FfiBehaviorYield request)
    {
        BehaviorLeafBinding leaf = binding.GetLeaf(request.LeafIndex, request.LeafKind);
        _ = ReadBool(request.JustEntered, "leaf just-entered flag");
        return leaf.Requirement.Kind switch
        {
            LeafKind.Condition => ResumeConditionNative(InvokeCondition(leaf)),
            LeafKind.Task => ResumeTaskNative(InvokeTask(leaf, request.JustEntered != 0)),
            LeafKind.Action => ResumeAction(leaf),
            _ => throw new InvalidOperationException(
                $"Managed leaf ordinal {request.LeafIndex} has unknown kind {leaf.Requirement.Kind}."),
        };
    }

    private static bool InvokeCondition(BehaviorLeafBinding leaf)
    {
        Func<bool> condition = leaf.Condition
            ?? throw new InvalidOperationException(
                $"Condition leaf '{leaf.Requirement.Name}' has no bound delegate.");
        return condition();
    }

    private LayerStatus InvokeTask(BehaviorLeafBinding leaf, bool justEntered)
    {
        Func<LayerStatus> task = leaf.Task
            ?? throw new InvalidOperationException(
                $"Task leaf '{leaf.Requirement.Name}' has no bound delegate.");
        _leafJustEntered = justEntered;
        try
        {
            LayerStatus result = task();
            BehaviorGuards.RequireLayerStatus(result, "taskResult");
            return result;
        }
        finally
        {
            _leafJustEntered = false;
        }
    }

    private FfiBehaviorYield ResumeAction(BehaviorLeafBinding leaf)
    {
        Action action = leaf.Action
            ?? throw new InvalidOperationException(
                $"Action leaf '{leaf.Requirement.Name}' has no bound delegate.");
        action();
        return ResumeActionNative();
    }

    private void DispatchStateChanged(
        BehaviorGraphBinding binding,
        FfiBehaviorYield change)
    {
        RegionDescriptor region = binding.GetRegion(change.RegionIndex);
        string? from = change.FromState == -1
            ? null
            : BehaviorGraphBinding.GetState(region, change.FromState, "source");
        if (change.ToState > int.MaxValue)
        {
            throw new InvalidOperationException(
                $"Native behavior destination state index {change.ToState} is too large.");
        }

        string to = BehaviorGraphBinding.GetState(region, (int)change.ToState, "destination");
        bool forced = ReadBool(change.Forced, "forced-state flag");
        OnStateChanged?.Invoke(
            this,
            new StateChangedEventArgs(region.Name, from, to, change.Priority, forced));
    }

    private void DispatchLeafAborted(
        BehaviorGraphBinding binding,
        FfiBehaviorYield aborted)
    {
        BehaviorLeafBinding leaf = binding.GetLeaf(aborted.LeafIndex, aborted.LeafKind);
        OnLeafAbort?.Invoke(leaf.Requirement.Name);
    }

    private static void ValidateYieldPadding(FfiBehaviorYield value)
    {
        if (value.Reserved0 != 0 || value.Reserved1 != 0 || value.Reserved2 != 0)
        {
            throw new InvalidOperationException(
                "Native behavior yield contained non-zero reserved bytes.");
        }
    }
}
