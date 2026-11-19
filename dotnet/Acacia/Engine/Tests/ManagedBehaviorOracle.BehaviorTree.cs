#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedBehaviorOracle
{
    private sealed class BtRegionRuntime : RegionRuntime
    {
        private readonly BtNodeRuntime _root;

        public BtRegionRuntime(ManagedBehaviorOracle runner, RegionDescriptor descriptor)
            : base(runner, descriptor)
        {
            _root = BtNodeRuntime.Create(runner, descriptor.Root!, "0");
        }

        public override LayerStatus Tick(float dt) => _root.Tick(dt);

        public override void Abort() => _root.Abort();

        public override IReadOnlyList<RegionRuntime> ActiveChildren()
        {
            var runs = new List<RegionRuntime>();
            _root.CollectRuns(runs);
            return runs;
        }

        public override void Capture(
            List<string> path,
            List<BtNodeStatus> nodeStatuses,
            List<ActiveDelayTimer> delays)
        {
            path.Add($"{RegionName}:bt");
            _root.Capture(nodeStatuses);
            foreach (var run in ActiveChildren())
            {
                run.Capture(path, new List<BtNodeStatus>(), delays);
            }
        }
    }

    private abstract class BtNodeRuntime
    {
        protected BtNodeRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
        {
            Runner = runner;
            Node = node;
            Path = path;
        }

        protected ManagedBehaviorOracle Runner { get; }

        protected BtNode Node { get; }

        protected string Path { get; }

        public LayerStatus LastStatus { get; protected set; } = LayerStatus.Running;

        protected bool IsActive { get; set; }

        public abstract LayerStatus Tick(float dt);

        public abstract void Abort();

        public virtual bool ShouldAbortLowerPriority() => false;

        public virtual void Capture(List<BtNodeStatus> nodeStatuses)
        {
            nodeStatuses.Add(new BtNodeStatus(Path, Node.Kind, LastStatus));
        }

        public virtual void CollectRuns(List<RegionRuntime> runs)
        {
        }

        public static BtNodeRuntime Create(
            ManagedBehaviorOracle runner,
            BtNode node,
            string path)
        {
            return node.Kind switch
            {
                BtNodeKind.Sequence => new SequenceRuntime(runner, node, path),
                BtNodeKind.Selector => new SelectorRuntime(runner, node, path),
                BtNodeKind.Parallel => new ParallelRuntime(runner, node, path),
                BtNodeKind.Invert => new InvertRuntime(runner, node, path),
                BtNodeKind.Repeat => new RepeatRuntime(runner, node, path),
                BtNodeKind.Cooldown => new CooldownRuntime(runner, node, path),
                BtNodeKind.Timeout => new TimeoutRuntime(runner, node, path),
                BtNodeKind.Guard => new GuardRuntime(runner, node, path),
                BtNodeKind.Wait => new WaitRuntime(runner, node, path),
                BtNodeKind.Task => new TaskRuntime(runner, node, path),
                BtNodeKind.Condition => new ConditionRuntime(runner, node, path),
                BtNodeKind.Run => new RunRuntime(runner, node, path),
                _ => throw new ArgumentOutOfRangeException(
                    nameof(node),
                    node.Kind,
                    "Unknown BT node kind."),
            };
        }

        protected static BtNodeRuntime[] CreateChildren(
            ManagedBehaviorOracle runner,
            BtNode node,
            string path)
        {
            var children = new BtNodeRuntime[node.Children.Count];
            for (var i = 0; i < node.Children.Count; i++)
            {
                children[i] = Create(runner, node.Children[i], $"{path}/{i}");
            }

            return children;
        }
    }

    private abstract class CompositeRuntime : BtNodeRuntime
    {
        protected readonly BtNodeRuntime[] Children;

        protected CompositeRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
            Children = CreateChildren(runner, node, path);
        }

        public override void Capture(List<BtNodeStatus> nodeStatuses)
        {
            base.Capture(nodeStatuses);
            foreach (var child in Children)
            {
                child.Capture(nodeStatuses);
            }
        }

        public override void CollectRuns(List<RegionRuntime> runs)
        {
            foreach (var child in Children)
            {
                child.CollectRuns(runs);
            }
        }

        public override void Abort()
        {
            for (var i = 0; i < Children.Length; i++)
            {
                Children[i].Abort();
            }

            IsActive = false;
        }

        public override bool ShouldAbortLowerPriority()
        {
            for (var i = 0; i < Children.Length; i++)
            {
                if (Children[i].ShouldAbortLowerPriority())
                {
                    return true;
                }
            }

            return false;
        }
    }

    private sealed class SequenceRuntime : CompositeRuntime
    {
        private int _current;

        public SequenceRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _current = 0;
                IsActive = true;
            }

            while (_current < Children.Length)
            {
                var status = Children[_current].Tick(dt);
                if (status == LayerStatus.Running)
                {
                    return LastStatus = LayerStatus.Running;
                }

                if (status == LayerStatus.Failure)
                {
                    IsActive = false;
                    return LastStatus = LayerStatus.Failure;
                }

                _current++;
            }

            IsActive = false;
            return LastStatus = LayerStatus.Success;
        }
    }

    private sealed class SelectorRuntime : CompositeRuntime
    {
        private int _current;

        public SelectorRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                _current = 0;
                IsActive = true;
            }

            if (_current > 0)
            {
                for (var i = 0; i < _current; i++)
                {
                    if (Children[i].ShouldAbortLowerPriority())
                    {
                        Children[_current].Abort();
                        _current = i;
                        break;
                    }
                }
            }

            while (_current < Children.Length)
            {
                var status = Children[_current].Tick(dt);
                if (status == LayerStatus.Running)
                {
                    return LastStatus = LayerStatus.Running;
                }

                if (status == LayerStatus.Success)
                {
                    IsActive = false;
                    return LastStatus = LayerStatus.Success;
                }

                _current++;
            }

            IsActive = false;
            return LastStatus = LayerStatus.Failure;
        }
    }

    private sealed class ParallelRuntime : CompositeRuntime
    {
        private readonly bool[] _done;
        private readonly LayerStatus[] _results;

        public ParallelRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
            _done = new bool[Children.Length];
            _results = new LayerStatus[Children.Length];
        }

        public override LayerStatus Tick(float dt)
        {
            if (!IsActive)
            {
                Array.Clear(_done, 0, _done.Length);
                IsActive = true;
            }

            var successes = 0;
            var failures = 0;

            for (var i = 0; i < Children.Length; i++)
            {
                if (!_done[i])
                {
                    var status = Children[i].Tick(dt);
                    if (status != LayerStatus.Running)
                    {
                        _done[i] = true;
                        _results[i] = status;
                    }
                }

                if (_done[i])
                {
                    if (_results[i] == LayerStatus.Success)
                    {
                        successes++;
                    }
                    else
                    {
                        failures++;
                    }
                }
            }

            LayerStatus? resolved = Node.ParallelPolicy switch
            {
                ParallelPolicy.RequireOne when successes > 0 => LayerStatus.Success,
                ParallelPolicy.RequireOne when failures == Children.Length => LayerStatus.Failure,
                ParallelPolicy.RequireAll when failures > 0 => LayerStatus.Failure,
                ParallelPolicy.RequireAll when successes == Children.Length => LayerStatus.Success,
                _ => null,
            };

            if (resolved is { } outcome)
            {
                for (var i = 0; i < Children.Length; i++)
                {
                    if (!_done[i])
                    {
                        Children[i].Abort();
                    }
                }

                IsActive = false;
                return LastStatus = outcome;
            }

            return LastStatus = LayerStatus.Running;
        }
    }

    private abstract class DecoratorRuntime : BtNodeRuntime
    {
        protected readonly BtNodeRuntime Child;

        protected DecoratorRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
            Child = Create(runner, node.Children[0], $"{path}/0");
        }

        public override void Capture(List<BtNodeStatus> nodeStatuses)
        {
            base.Capture(nodeStatuses);
            Child.Capture(nodeStatuses);
        }

        public override void CollectRuns(List<RegionRuntime> runs) => Child.CollectRuns(runs);

        public override void Abort()
        {
            Child.Abort();
            IsActive = false;
        }

        public override bool ShouldAbortLowerPriority() => Child.ShouldAbortLowerPriority();
    }

    private sealed class InvertRuntime : DecoratorRuntime
    {
        public InvertRuntime(ManagedBehaviorOracle runner, BtNode node, string path)
            : base(runner, node, path)
        {
        }

        public override LayerStatus Tick(float dt)
        {
            var status = Child.Tick(dt);
            return LastStatus = status switch
            {
                LayerStatus.Success => LayerStatus.Failure,
                LayerStatus.Failure => LayerStatus.Success,
                _ => LayerStatus.Running,
            };
        }
    }
}
