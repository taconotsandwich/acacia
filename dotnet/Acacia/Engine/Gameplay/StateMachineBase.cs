namespace Acacia.Engine.Gameplay;

/// <summary>
/// Deterministic, priority-sorted, single-step finite state machine.
/// Subclassed by code generated from <c>.acacia</c> node files.
/// </summary>
public abstract class StateMachineBase
{
    private const string AnyStateKey = "*";

    private sealed class StateRecord
    {
        public Action[]? OnEnter;
        public Action[]? OnUpdate;
        public Action[]? OnExit;
    }

    private sealed class TransitionRecord
    {
        public string From = string.Empty;
        public string To = string.Empty;
        public int Priority;
        public float Delay;
        public Func<bool> Condition = static () => false;
        public Func<bool>? Guard;
        public float Timer;
        public int DeclarationIndex;
    }

    private readonly List<string> _stateOrder = new();
    private readonly Dictionary<string, StateRecord> _states = new(StringComparer.Ordinal);
    private readonly Dictionary<string, List<TransitionRecord>> _transitionsByFrom =
        new(StringComparer.Ordinal);
    private readonly List<TransitionRecord> _anyStateTransitions = new();
    private int _nextDeclarationIndex;

    /// <summary>Current active state name. Serialized for save/load.</summary>
    public string CurrentState { get; private set; } = string.Empty;

    /// <summary>Previous state name. Null if no transition has occurred.</summary>
    public string? PreviousState { get; private set; }

    /// <summary>True once <see cref="Tick"/> has run the initial state's on_enter.</summary>
    public bool IsInitialized { get; private set; }

    /// <summary>Name of the initial state as defined in TOML.</summary>
    public string InitialState { get; private set; } = string.Empty;

    /// <summary>Raised synchronously after a state transition completes (after on_enter of the new state).</summary>
    public event EventHandler<StateChangedEventArgs>? OnStateChanged;

    /// <summary>Register a state with optional enter/update/exit action lists. Called by the generated constructor.</summary>
    protected void DefineState(
        string name,
        Action[]? onEnter = null,
        Action[]? onUpdate = null,
        Action[]? onExit = null)
    {
        if (name is null)
            throw new ArgumentNullException(nameof(name));
        if (_states.ContainsKey(name))
            throw new InvalidOperationException($"state '{name}' is already defined");

        _stateOrder.Add(name);
        _states.Add(name, new StateRecord
        {
            OnEnter = onEnter,
            OnUpdate = onUpdate,
            OnExit = onExit,
        });
    }

    /// <summary>Register a transition from <paramref name="from"/> (or <c>"*"</c>) to <paramref name="to"/>. Called by the generated constructor.</summary>
    protected void DefineTransition(
        string from,
        string to,
        int priority = 0,
        float delay = 0.0f,
        Func<bool>? condition = null,
        Func<bool>? guard = null)
    {
        if (from is null)
            throw new ArgumentNullException(nameof(from));
        if (to is null)
            throw new ArgumentNullException(nameof(to));
        if (condition is null)
            throw new ArgumentNullException(nameof(condition));

        if (!_states.ContainsKey(to))
            throw new InvalidOperationException(
                $"transition target state '{to}' is not defined");
        if (from != AnyStateKey && !_states.ContainsKey(from))
            throw new InvalidOperationException(
                $"transition source state '{from}' is not defined");

        var record = new TransitionRecord
        {
            From = from,
            To = to,
            Priority = priority,
            Delay = delay,
            Condition = condition,
            Guard = guard,
            Timer = 0f,
            DeclarationIndex = _nextDeclarationIndex++,
        };

        if (from == AnyStateKey)
        {
            _anyStateTransitions.Add(record);
        }
        else
        {
            if (!_transitionsByFrom.TryGetValue(from, out var bucket))
            {
                bucket = new List<TransitionRecord>();
                _transitionsByFrom.Add(from, bucket);
            }
            bucket.Add(record);
        }
    }

    /// <summary>Set the initial state. Called last by the generated constructor; finalizes transition ordering.</summary>
    protected void SetInitialState(string name)
    {
        if (name is null)
            throw new ArgumentNullException(nameof(name));
        if (!_states.ContainsKey(name))
            throw new InvalidOperationException(
                $"initial state '{name}' is not defined");

        InitialState = name;
        CurrentState = name;
        PreviousState = null;
        IsInitialized = false;

        foreach (var bucket in _transitionsByFrom.Values)
            SortStable(bucket);
        SortStable(_anyStateTransitions);
    }

    private static void SortStable(List<TransitionRecord> list)
    {
        list.Sort(static (a, b) =>
        {
            var cmp = a.Priority.CompareTo(b.Priority);
            return cmp != 0 ? cmp : a.DeclarationIndex.CompareTo(b.DeclarationIndex);
        });
    }

    /// <summary>Advance the state machine by one frame. Called by <c>AcaciaScript.Update</c>.</summary>
    public void Tick(float deltaTime)
    {
        if (!IsInitialized)
        {
            IsInitialized = true;
            InvokeActions(_states[CurrentState].OnEnter);
            return;
        }

        if (_transitionsByFrom.TryGetValue(CurrentState, out var stateBucket))
        {
            for (int i = 0; i < stateBucket.Count; i++)
                stateBucket[i].Timer += deltaTime;
        }
        for (int i = 0; i < _anyStateTransitions.Count; i++)
            _anyStateTransitions[i].Timer += deltaTime;

        if (stateBucket is not null)
        {
            for (int i = 0; i < stateBucket.Count; i++)
            {
                if (TryEvaluate(stateBucket[i]))
                {
                    FireTransition(stateBucket[i], wasForced: false);
                    return;
                }
            }
        }

        for (int i = 0; i < _anyStateTransitions.Count; i++)
        {
            var t = _anyStateTransitions[i];
            if (t.To == CurrentState)
                continue;
            if (TryEvaluate(t))
            {
                FireTransition(t, wasForced: false);
                return;
            }
        }

        InvokeActions(_states[CurrentState].OnUpdate);
    }

    // Returns true if this transition should fire now. Mutates the timer on cancel/wait outcomes.
    private static bool TryEvaluate(TransitionRecord t)
    {
        if (!t.Condition())
        {
            t.Timer = 0f;
            return false;
        }

        if (t.Delay <= 0f)
            return true;

        if (t.Timer < t.Delay)
            return false;

        if (t.Guard is not null && !t.Guard())
        {
            t.Timer = 0f;
            return false;
        }

        return true;
    }

    private void FireTransition(TransitionRecord t, bool wasForced)
    {
        var fromState = CurrentState;
        InvokeActions(_states[fromState].OnExit);

        PreviousState = fromState;
        CurrentState = t.To;
        ResetAllTimers();

        InvokeActions(_states[CurrentState].OnEnter);

        OnStateChanged?.Invoke(this, new StateChangedEventArgs(
            fromState, CurrentState, t.Priority, wasForced));
    }

    private void ResetAllTimers()
    {
        foreach (var bucket in _transitionsByFrom.Values)
            for (int i = 0; i < bucket.Count; i++)
                bucket[i].Timer = 0f;
        for (int i = 0; i < _anyStateTransitions.Count; i++)
            _anyStateTransitions[i].Timer = 0f;
    }

    private static void InvokeActions(Action[]? actions)
    {
        if (actions is null)
            return;
        for (int i = 0; i < actions.Length; i++)
            actions[i]();
    }

    /// <summary>Immediately transition to <paramref name="targetState"/>, bypassing all conditions and delays.</summary>
    public void ForceTransition(string targetState)
    {
        if (targetState is null)
            throw new ArgumentNullException(nameof(targetState));
        if (!_states.ContainsKey(targetState))
            throw new ArgumentException(
                $"state '{targetState}' is not defined", nameof(targetState));

        var fromState = CurrentState;
        InvokeActions(_states[fromState].OnExit);

        PreviousState = fromState;
        CurrentState = targetState;
        IsInitialized = true;
        ResetAllTimers();

        InvokeActions(_states[CurrentState].OnEnter);

        OnStateChanged?.Invoke(this, new StateChangedEventArgs(
            fromState, CurrentState, 0, wasForced: true));
    }

    /// <summary>Reset to the initial state. Runs on_exit of the current state but does not raise <see cref="OnStateChanged"/>; the next <see cref="Tick"/> runs on_enter as first-tick logic.</summary>
    public void Reset()
    {
        if (IsInitialized)
            InvokeActions(_states[CurrentState].OnExit);

        CurrentState = InitialState;
        PreviousState = null;
        IsInitialized = false;
        ResetAllTimers();
    }

    /// <summary>Returns all defined state names in insertion order.</summary>
    public IReadOnlyList<string> GetStateNames() => _stateOrder.ToArray();

    /// <summary>Returns transitions from the given source (or <c>"*"</c>) in priority order.</summary>
    public IReadOnlyList<TransitionInfo> GetTransitionsFrom(string stateName)
    {
        if (stateName is null)
            throw new ArgumentNullException(nameof(stateName));

        var source = stateName == AnyStateKey
            ? _anyStateTransitions
            : (_transitionsByFrom.TryGetValue(stateName, out var bucket) ? bucket : null);

        if (source is null || source.Count == 0)
            return Array.Empty<TransitionInfo>();

        var result = new TransitionInfo[source.Count];
        for (int i = 0; i < source.Count; i++)
        {
            var t = source[i];
            result[i] = new TransitionInfo
            {
                From = t.From,
                To = t.To,
                Priority = t.Priority,
                Delay = t.Delay,
                HasGuardCondition = t.Guard is not null,
            };
        }
        return result;
    }

    /// <summary>Returns the current accumulated delay timer for the matching transition, or 0 if no match.</summary>
    public float GetDelayTimer(string from, string to)
    {
        if (from is null)
            throw new ArgumentNullException(nameof(from));
        if (to is null)
            throw new ArgumentNullException(nameof(to));

        var source = from == AnyStateKey
            ? _anyStateTransitions
            : (_transitionsByFrom.TryGetValue(from, out var bucket) ? bucket : null);

        if (source is null)
            return 0f;

        for (int i = 0; i < source.Count; i++)
        {
            if (source[i].To == to)
                return source[i].Timer;
        }
        return 0f;
    }

    /// <summary>Re-entry hook for the serializer: rebinds <see cref="CurrentState"/> to a saved value so the next tick runs on_enter for the restored state.</summary>
    internal void RestoreState(string stateName)
    {
        if (stateName is null)
            throw new ArgumentNullException(nameof(stateName));
        if (!_states.ContainsKey(stateName))
            throw new InvalidOperationException(
                $"state '{stateName}' is not defined");

        CurrentState = stateName;
        IsInitialized = false;
    }

    // Enumerates transitions whose delay timer has accumulated. Used by StateMachineDebug.
    internal IEnumerable<(string From, string To, float Elapsed, float Required)> SnapshotActiveTimers()
    {
        foreach (var bucket in _transitionsByFrom.Values)
        {
            for (int i = 0; i < bucket.Count; i++)
            {
                var t = bucket[i];
                if (t.Timer > 0f)
                    yield return (t.From, t.To, t.Timer, t.Delay);
            }
        }
        for (int i = 0; i < _anyStateTransitions.Count; i++)
        {
            var t = _anyStateTransitions[i];
            if (t.Timer > 0f)
                yield return (t.From, t.To, t.Timer, t.Delay);
        }
    }
}
