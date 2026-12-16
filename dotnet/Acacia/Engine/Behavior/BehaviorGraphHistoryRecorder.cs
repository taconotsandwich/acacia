#nullable enable

using System.Collections.ObjectModel;

namespace Acacia.Engine.Behavior;

/// <summary>Records behavior-graph state-change history. Mirrors the v1 <c>StateMachineHistoryRecorder</c>.</summary>
internal sealed class BehaviorGraphHistoryRecorder
{
    private readonly List<BehaviorStateChangeRecord> _records = new();
    private readonly int _capacity;

    /// <summary>Initializes a new instance of the <see cref="BehaviorGraphHistoryRecorder"/> class.</summary>
    /// <param name="capacity">The maximum number of records to retain.</param>
    public BehaviorGraphHistoryRecorder(int capacity = 64)
    {
        if (capacity <= 0)
        {
            throw new ArgumentOutOfRangeException(nameof(capacity));
        }

        _capacity = capacity;
    }

    /// <summary>Gets the recorded history.</summary>
    public IReadOnlyList<BehaviorStateChangeRecord> Records =>
        new ReadOnlyCollection<BehaviorStateChangeRecord>(_records);

    /// <summary>Records a state change.</summary>
    public void Record(BehaviorStateChangeRecord record)
    {
        _records.Add(record);
        while (_records.Count > _capacity)
        {
            _records.RemoveAt(0);
        }
    }

    /// <summary>Clears the recorded history.</summary>
    public void Clear() => _records.Clear();
}
