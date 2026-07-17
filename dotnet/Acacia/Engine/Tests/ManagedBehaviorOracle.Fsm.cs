#nullable enable

using System;
using System.Collections.Generic;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

internal sealed partial class ManagedBehaviorOracle
{
    private sealed class FsmRegionRuntime : RegionRuntime
    {
        private sealed class TransitionState
        {
            public TransitionState(TransitionDescriptor descriptor, int declarationIndex)
            {
                Descriptor = descriptor;
                DeclarationIndex = declarationIndex;
            }

            public TransitionDescriptor Descriptor { get; }

            public int DeclarationIndex { get; }

            public float Timer { get; set; }
        }

        private readonly Dictionary<string, StateDescriptor> _states = new(StringComparer.Ordinal);
        private readonly List<TransitionState> _allTransitions = new();
        private readonly Dictionary<string, List<TransitionState>> _transitionsByState =
            new(StringComparer.Ordinal);
        private readonly List<TransitionState> _anyStateTransitions = new();

        private string? _currentState;
        private string? _previousState;
        private RegionRuntime? _bodyRuntime;
        private LayerStatus _bodyStatus = LayerStatus.Running;

        public FsmRegionRuntime(ManagedBehaviorOracle runner, RegionDescriptor descriptor)
            : base(runner, descriptor)
        {
            foreach (var state in descriptor.States)
            {
                _states[state.Name] = state;
            }

            var index = 0;
            foreach (var transition in descriptor.Transitions)
            {
                var state = new TransitionState(transition, index++);
                _allTransitions.Add(state);

                if (transition.IsAnyState)
                {
                    _anyStateTransitions.Add(state);
                }
                else
                {
                    if (!_transitionsByState.TryGetValue(transition.From, out var list))
                    {
                        list = new List<TransitionState>();
                        _transitionsByState[transition.From] = list;
                    }

                    list.Add(state);
                }
            }

            foreach (var bucket in _transitionsByState.Values)
            {
                SortStable(bucket);
            }

            SortStable(_anyStateTransitions);
        }

        public string? CurrentState => _currentState;

        public string? PreviousState => _previousState;

        public RegionRuntime? ActiveBodyRuntime => _bodyRuntime;

        public bool HasState(string state) => _states.ContainsKey(state);

        public override LayerStatus Tick(float dt)
        {
            if (_currentState is null)
            {
                EnterInitialState();
                return CurrentReportedStatus();
            }

            for (var i = 0; i < _allTransitions.Count; i++)
            {
                _allTransitions[i].Timer += dt;
            }

            if (_bodyRuntime is not null)
            {
                _bodyStatus = _bodyRuntime.Tick(dt);
            }

            if (TryTransition())
            {
                return CurrentReportedStatus();
            }

            if (_states.TryGetValue(_currentState, out var definition))
            {
                InvokeActions(definition.OnUpdate);
            }

            return CurrentReportedStatus();
        }

        private LayerStatus CurrentReportedStatus()
        {
            if (_currentState is not null
                && _states.TryGetValue(_currentState, out var def)
                && def.Terminal is { } terminal)
            {
                return terminal;
            }

            return LayerStatus.Running;
        }

        private bool TryTransition()
        {
            var stateBucket = _transitionsByState.TryGetValue(_currentState!, out var list)
                ? list
                : null;

            if (stateBucket is not null)
            {
                var fired = EvaluateBucket(stateBucket, skipSelfTarget: false);
                if (fired is not null)
                {
                    ChangeState(fired.Descriptor.To, fired.Descriptor.Priority, forced: false);
                    return true;
                }
            }

            var anyFired = EvaluateBucket(_anyStateTransitions, skipSelfTarget: true);
            if (anyFired is not null)
            {
                ChangeState(anyFired.Descriptor.To, anyFired.Descriptor.Priority, forced: false);
                return true;
            }

            return false;
        }

        private TransitionState? EvaluateBucket(List<TransitionState> bucket, bool skipSelfTarget)
        {
            for (var i = 0; i < bucket.Count; i++)
            {
                var entry = bucket[i];
                var transition = entry.Descriptor;

                if (skipSelfTarget && string.Equals(
                        transition.To,
                        _currentState,
                        StringComparison.Ordinal))
                {
                    continue;
                }

                if (transition.OnStatus is { } onStatus)
                {
                    if (_bodyRuntime is not null && _bodyStatus == onStatus)
                    {
                        return entry;
                    }

                    continue;
                }

                if (TryEvaluate(entry))
                {
                    return entry;
                }
            }

            return null;
        }

        private bool TryEvaluate(TransitionState entry)
        {
            var transition = entry.Descriptor;

            if (transition.Condition is not null
                && !Runner.RequireCondition(transition.Condition)())
            {
                entry.Timer = 0f;
                return false;
            }

            if (transition.Delay <= 0f)
            {
                return true;
            }

            if (entry.Timer < transition.Delay)
            {
                return false;
            }

            if (transition.Guard is not null
                && !Runner.RequireCondition(transition.Guard)())
            {
                entry.Timer = 0f;
                return false;
            }

            return true;
        }

        public void ForceState(string state)
        {
            BehaviorGuards.RequireName(state, nameof(state));
            if (!_states.ContainsKey(state))
            {
                throw new ArgumentException(
                    $"State '{state}' is not registered in region '{RegionName}'.",
                    nameof(state));
            }

            ChangeState(state, 0, forced: true);
        }

        private void ChangeState(string toState, int priority, bool forced)
        {
            var fromState = _currentState;

            if (fromState is not null && _states.TryGetValue(fromState, out var fromDefinition))
            {
                TearDownBody();
                InvokeActions(fromDefinition.OnExit);
            }

            _previousState = fromState;
            _currentState = toState;
            ResetAllTimers();

            if (_states.TryGetValue(toState, out var toDefinition))
            {
                EnterBody(toDefinition);
                InvokeActions(toDefinition.OnEnter);
            }

            Runner.RaiseStateChanged(RegionName, fromState, toState, priority, forced);
        }

        private void EnterInitialState()
        {
            var initial = Descriptor.InitialState!;
            _currentState = initial;
            ResetAllTimers();

            if (_states.TryGetValue(initial, out var definition))
            {
                EnterBody(definition);
                InvokeActions(definition.OnEnter);
            }

            Runner.RaiseStateChanged(RegionName, null, initial, 0, false);
        }

        private void EnterBody(StateDescriptor state)
        {
            _bodyStatus = LayerStatus.Running;
            _bodyRuntime = state.Body is null ? null : Runner.BuildRegionRuntime(state.Body);
        }

        private void TearDownBody()
        {
            _bodyRuntime?.Abort();
            _bodyRuntime = null;
            _bodyStatus = LayerStatus.Running;
        }

        private void ResetAllTimers()
        {
            for (var i = 0; i < _allTransitions.Count; i++)
            {
                _allTransitions[i].Timer = 0f;
            }
        }

        private void InvokeActions(IReadOnlyList<string> actions)
        {
            for (var i = 0; i < actions.Count; i++)
            {
                Runner.RequireAction(actions[i])();
            }
        }

        public override void Abort() => TearDownBody();

        public override void Capture(
            List<string> path,
            List<BtNodeStatus> nodeStatuses,
            List<ActiveDelayTimer> delays)
        {
            if (_currentState is not null)
            {
                path.Add($"{RegionName}:{_currentState}");

                for (var i = 0; i < _allTransitions.Count; i++)
                {
                    var entry = _allTransitions[i];
                    if (entry.Descriptor.Delay > 0f && entry.Timer > 0f)
                    {
                        delays.Add(new ActiveDelayTimer(
                            RegionName,
                            entry.Descriptor.From,
                            entry.Descriptor.To,
                            entry.Timer,
                            entry.Descriptor.Delay));
                    }
                }
            }

            _bodyRuntime?.Capture(path, nodeStatuses, delays);
        }

        private static void SortStable(List<TransitionState> list)
        {
            list.Sort(static (a, b) =>
            {
                var byPriority = a.Descriptor.Priority.CompareTo(b.Descriptor.Priority);
                return byPriority != 0
                    ? byPriority
                    : a.DeclarationIndex.CompareTo(b.DeclarationIndex);
            });
        }
    }
}
