#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedBehaviorOracle
{
    private sealed class WaitRuntime : BtNodeRuntime
    {
        private float _elapsed;

        public WaitRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _elapsed = 0f;
                IsActive = true;
            }

            _elapsed += dt;
            if (_elapsed >= Node.Seconds)
            {
                IsActive = false;
                return LastStatus = LayerStatus.Success;
            }

            return LastStatus = LayerStatus.Running;
        }

        public override void Abort()
        {
            IsActive = false;
            _elapsed = 0f;
        }
    }

    private sealed class TaskRuntime : BtNodeRuntime
    {
        private ulong _execution;

        public TaskRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var justEntered = !IsActive;
            if (justEntered)
            {
                _execution = Runner.NextExecution();
            }

            IsActive = true;

            var prevName = Runner._activeLeafName;
            var prevEntered = Runner._activeLeafJustEntered;
            var prevExecution = Runner._activeLeafExecution;
            Runner._activeLeafName = Node.LeafName;
            Runner._activeLeafJustEntered = justEntered;
            Runner._activeLeafExecution = _execution;
            LayerStatus status;
            try
            {
                status = Node.TaskConfig is { } config
                    ? Runner._activations.Tick(
                        Runner._taskFactories[new LeafRequirement(Node.LeafName!, LeafKind.Task, config)],
                        Runner.TaskContext(_execution, dt))
                    : Runner.RequireTask(Node.LeafName!)();
                BehaviorGuards.RequireLayerStatus(status, Node.LeafName!);
            }
            finally
            {
                Runner._activeLeafName = prevName;
                Runner._activeLeafJustEntered = prevEntered;
                Runner._activeLeafExecution = prevExecution;
            }

            if (status != LayerStatus.Running)
            {
                IsActive = false;
                Runner.EndExecution(_execution);
                Runner.RaiseTaskExit(Node.LeafName!, _execution, status, ExitCause.Completed);
            }

            return LastStatus = status;
        }

        public override void Abort()
        {
            if (IsActive)
            {
                IsActive = false;
                Runner.EndExecution(_execution);
                Runner.RaiseTaskExit(
                    Node.LeafName!,
                    _execution,
                    LayerStatus.Running,
                    Runner._teardownCause);
            }
        }
    }

    private sealed class ConditionRuntime : BtNodeRuntime
    {
        public ConditionRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var value = Runner.RequireCondition(Node.LeafName!)();
            return LastStatus = value ? LayerStatus.Success : LayerStatus.Failure;
        }

        public override void Abort() => IsActive = false;
    }

    private sealed class RunRuntime : BtNodeRuntime
    {
        private RegionRuntime? _region;

        public RunRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _region = Runner.BuildRegionRuntime(Node.LeafName!);
                IsActive = true;
            }

            var status = _region!.Tick(dt);
            if (status != LayerStatus.Running)
            {
                _region.Abort();
                _region = null;
                IsActive = false;
            }

            return LastStatus = status;
        }

        public override void Abort()
        {
            if (IsActive)
            {
                _region?.Abort();
                _region = null;
                IsActive = false;
            }
        }

        public override void CollectRuns(List<RegionRuntime> runs)
        {
            if (_region is not null)
            {
                runs.Add(_region);
            }
        }
    }

    private Func<bool> RequireCondition(string name)
    {
        if (_leaves.TryGetCondition(name, out var condition))
        {
            return condition;
        }

        throw new InvalidOperationException(
            $"Behavior graph references missing condition '{name}'.");
    }

    private Func<LayerStatus> RequireTask(string name)
    {
        if (_leaves.TryGetTask(name, out var task))
        {
            return task;
        }

        throw new InvalidOperationException($"Behavior graph references missing task '{name}'.");
    }

    private Action RequireAction(string name)
    {
        if (_leaves.TryGetAction(name, out var action))
        {
            return action;
        }

        throw new InvalidOperationException($"Behavior graph references missing action '{name}'.");
    }
}
