using System.Diagnostics;
using System.Runtime.CompilerServices;

namespace Acacia.Engine.Gameplay;

/// <summary>Utility for runtime inspection of state machine internals. Used by the editor debug overlay and state history log.</summary>
public static class StateMachineDebug
{
    private static readonly ConditionalWeakTable<StateMachineBase, RecorderState> Recorders = new();

    /// <summary>Capture a snapshot of the machine's current state and active delay timers.</summary>
    public static StateMachineSnapshot Capture(StateMachineBase machine)
    {
        if (machine is null)
            throw new ArgumentNullException(nameof(machine));

        List<DelayTimerSnapshot>? active = null;
        foreach (var entry in machine.SnapshotActiveTimers())
        {
            active ??= new List<DelayTimerSnapshot>();
            active.Add(new DelayTimerSnapshot
            {
                From = entry.From,
                To = entry.To,
                Elapsed = entry.Elapsed,
                Required = entry.Required,
            });
        }

        return new StateMachineSnapshot
        {
            CurrentState = machine.CurrentState,
            PreviousState = machine.PreviousState,
            ActiveDelayTimers = (IReadOnlyList<DelayTimerSnapshot>?)active?.ToArray()
                ?? Array.Empty<DelayTimerSnapshot>(),
        };
    }

    /// <summary>Attach a bounded ring-buffer history recorder. Dispose to stop recording.</summary>
    public static IDisposable AttachHistoryRecorder(StateMachineBase machine, int maxEntries = 256)
    {
        if (machine is null)
            throw new ArgumentNullException(nameof(machine));
        if (maxEntries <= 0)
            throw new ArgumentOutOfRangeException(nameof(maxEntries), "maxEntries must be positive");

        var state = new RecorderState(machine, maxEntries);
        Recorders.AddOrUpdate(machine, state);
        machine.OnStateChanged += state.Handler;
        return state;
    }

    /// <summary>Retrieve the recorded history (oldest first), or empty if no recorder is attached.</summary>
    public static IReadOnlyList<StateHistoryEntry> GetHistory(StateMachineBase machine)
    {
        if (machine is null)
            throw new ArgumentNullException(nameof(machine));

        return Recorders.TryGetValue(machine, out var state)
            ? state.Snapshot()
            : Array.Empty<StateHistoryEntry>();
    }

    private sealed class RecorderState : IDisposable
    {
        private readonly StateMachineBase _machine;
        private readonly StateHistoryEntry[] _buffer;
        private readonly long _attachTicks;
        private int _head;
        private int _count;
        private bool _disposed;

        public EventHandler<StateChangedEventArgs> Handler { get; }

        public RecorderState(StateMachineBase machine, int maxEntries)
        {
            _machine = machine;
            _buffer = new StateHistoryEntry[maxEntries];
            _attachTicks = Stopwatch.GetTimestamp();
            Handler = OnStateChanged;
        }

        private void OnStateChanged(object? sender, StateChangedEventArgs args)
        {
            if (_disposed)
                return;

            var elapsed = (float)((Stopwatch.GetTimestamp() - _attachTicks)
                / (double)Stopwatch.Frequency);

            _buffer[_head] = new StateHistoryEntry
            {
                Timestamp = elapsed,
                FromState = args.FromState,
                ToState = args.ToState,
                WasForced = args.WasForced,
            };
            _head = (_head + 1) % _buffer.Length;
            if (_count < _buffer.Length)
                _count++;
        }

        public StateHistoryEntry[] Snapshot()
        {
            var result = new StateHistoryEntry[_count];
            var start = _count < _buffer.Length ? 0 : _head;
            for (int i = 0; i < _count; i++)
                result[i] = _buffer[(start + i) % _buffer.Length];
            return result;
        }

        public void Dispose()
        {
            if (_disposed)
                return;
            _disposed = true;
            _machine.OnStateChanged -= Handler;
            Recorders.Remove(_machine);
        }
    }
}

/// <summary>Immutable snapshot of a state machine's runtime state.</summary>
public readonly struct StateMachineSnapshot
{
    public string CurrentState { get; init; }
    public string? PreviousState { get; init; }
    public IReadOnlyList<DelayTimerSnapshot> ActiveDelayTimers { get; init; }
}

/// <summary>Snapshot of a single transition's accumulated delay timer.</summary>
public readonly struct DelayTimerSnapshot
{
    public string From { get; init; }
    public string To { get; init; }
    public float Elapsed { get; init; }
    public float Required { get; init; }
}

/// <summary>One entry in a state machine's recorded transition history.</summary>
public readonly struct StateHistoryEntry
{
    public float Timestamp { get; init; }
    public string FromState { get; init; }
    public string ToState { get; init; }
    public bool WasForced { get; init; }
}
