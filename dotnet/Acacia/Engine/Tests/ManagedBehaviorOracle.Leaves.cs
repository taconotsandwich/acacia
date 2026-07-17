#nullable enable

using System;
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
        public TaskRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var justEntered = !IsActive;
            IsActive = true;

            var task = Runner.RequireTask(Node.LeafName!);

            var prevName = Runner._activeLeafName;
            var prevEntered = Runner._activeLeafJustEntered;
            Runner._activeLeafName = Node.LeafName;
            Runner._activeLeafJustEntered = justEntered;
            try
            {
                var status = task();
                BehaviorGuards.RequireLayerStatus(status, Node.LeafName!);
                if (status != LayerStatus.Running)
                {
                    IsActive = false;
                }

                return LastStatus = status;
            }
            finally
            {
                Runner._activeLeafName = prevName;
                Runner._activeLeafJustEntered = prevEntered;
            }
        }

        public override void Abort()
        {
            if (IsActive)
            {
                IsActive = false;
                if (Node.LeafName is not null)
                {
                    Runner.RaiseLeafAbort(Node.LeafName);
                }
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
