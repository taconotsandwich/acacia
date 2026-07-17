#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedBehaviorOracle
{
    private sealed class RepeatRuntime : DecoratorRuntime
    {
        private int _completed;

        public RepeatRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _completed = 0;
                IsActive = true;
            }

            var status = Child.Tick(dt);
            if (status == LayerStatus.Running)
            {
                return LastStatus = LayerStatus.Running;
            }

            _completed++;

            if (Node.RepeatCount >= 0 && _completed >= Node.RepeatCount)
            {
                IsActive = false;
                return LastStatus = LayerStatus.Success;
            }

            return LastStatus = LayerStatus.Running;
        }
    }

    private sealed class CooldownRuntime : DecoratorRuntime
    {
        private float _sinceCompletion;
        private bool _primed;

        public CooldownRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (_primed)
            {
                _sinceCompletion += dt;
                if (_sinceCompletion < Node.Seconds)
                {
                    return LastStatus = LayerStatus.Failure;
                }
            }

            var status = Child.Tick(dt);
            if (status != LayerStatus.Running)
            {
                _primed = true;
                _sinceCompletion = 0f;
            }

            return LastStatus = status;
        }

        public override void Abort()
        {
            base.Abort();
            _primed = false;
            _sinceCompletion = 0f;
        }
    }

    private sealed class TimeoutRuntime : DecoratorRuntime
    {
        private float _elapsed;

        public TimeoutRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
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
            if (_elapsed > Node.Seconds)
            {
                Child.Abort();
                IsActive = false;
                return LastStatus = LayerStatus.Failure;
            }

            var status = Child.Tick(dt);
            if (status != LayerStatus.Running)
            {
                IsActive = false;
            }

            return LastStatus = status;
        }
    }

    private sealed class GuardRuntime : DecoratorRuntime
    {
        public GuardRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var passes = Runner.RequireCondition(Node.LeafName!)();
            if (!passes)
            {
                if (Node.AbortPolicy is AbortPolicy.Self or AbortPolicy.Both)
                {
                    Child.Abort();
                }

                return LastStatus = LayerStatus.Failure;
            }

            return LastStatus = Child.Tick(dt);
        }

        public override bool ShouldAbortLowerPriority() =>
            Node.AbortPolicy is AbortPolicy.LowerPriority or AbortPolicy.Both
            && Runner.RequireCondition(Node.LeafName!)();
    }
}
