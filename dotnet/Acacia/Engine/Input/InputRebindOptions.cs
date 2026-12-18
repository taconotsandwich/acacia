namespace Acacia.Engine.Input;

public readonly record struct InputRebindOptions(
    InputControlPath CancelWith = default,
    TimeSpan Timeout = default,
    InputConflictPolicy Conflicts = InputConflictPolicy.Reject
);
