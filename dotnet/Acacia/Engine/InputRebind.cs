namespace Acacia.Engine;

public enum InputConflictPolicy : byte { Reject, Swap, Allow }
public enum InputRebindStatus : byte { Listening, Completed, Canceled, TimedOut, Rejected }
public readonly record struct InputRebindOptions(InputControlPath CancelWith = default, TimeSpan Timeout = default,
    InputConflictPolicy Conflicts = InputConflictPolicy.Reject);
public delegate void InputRebindHandler(in InputRebind rebind);

public readonly struct InputRebind
{
    private readonly InputRebindOperation? _operation;
    internal InputRebind(InputRebindOperation operation) => _operation = operation;
    public bool IsValid => _operation is not null && !_operation.Session.HasEnded && _operation.Slot.User.IsValid;
    public InputRebindStatus Status { get { _operation?.Refresh(); return _operation?.Status ?? InputRebindStatus.Canceled; } }
    public InputBindingSlot Slot => _operation?.Slot ?? default;
    public InputControlPath Candidate { get { _operation?.Refresh(); return _operation?.Candidate ?? default; } }
    public InputBindingSlot SwappedWith { get { _operation?.Refresh(); return _operation?.SwappedWith ?? default; } }
    public void Cancel() => _operation?.Cancel();
}

internal sealed class InputRebindOperation
{
    internal InputSession Session { get; }
    internal InputBindingSlot Slot { get; }
    internal ulong Handle { get; }
    internal InputRebindStatus Status { get; private set; }
    internal InputControlPath Candidate { get; private set; }
    internal InputBindingSlot SwappedWith { get; private set; }

    internal InputRebindOperation(InputSession session, InputBindingSlot slot, ulong handle)
    { Session = session; Slot = slot; Handle = handle; }

    internal unsafe void Refresh()
    {
        if (Status != InputRebindStatus.Listening) return;
        InputRebindState state = default;
        if (Session.HasEnded || NativeMethods.acacia_input_rebind_get_state(Slot.User.Index, Handle, (IntPtr)(&state)) == 0)
        { Status = InputRebindStatus.Canceled; return; }
        Status = (InputRebindStatus)state.Status;
        Candidate = new(state.Candidate);
        SwappedWith = new(state.Swapped);
    }

    internal void Cancel()
    {
        if (Status != InputRebindStatus.Listening) return;
        _ = NativeMethods.acacia_input_rebind_cancel(Slot.User.Index, Handle);
        Refresh();
    }
}

internal sealed partial class InputSession
{
    private readonly List<InputRebindOperation> _rebinds = new();

    internal unsafe InputRebind StartRebind(InputBindingSlot slot, in InputRebindOptions options)
    {
        if (options.Timeout < TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(options));
        EnumGuards.ThrowIfUndefined(options.Conflicts, nameof(options));
        InputBindingKey key = slot.Key;
        ulong handle = NativeMethods.acacia_input_rebind_start((IntPtr)(&key), options.CancelWith.Id,
            options.Timeout.TotalSeconds, (byte)options.Conflicts);
        if (handle == 0) throw new InvalidOperationException(NativeErrors.Describe("Input rebind start failed"));
        var operation = new InputRebindOperation(this, slot, handle);
        _rebinds.Add(operation);
        return new(operation);
    }

    private void CancelRebinds()
    {
        foreach (var operation in _rebinds) operation.Cancel();
        _rebinds.Clear();
    }

    internal List<InputRebindOperation>? TakeFinishedRebinds()
    {
        List<InputRebindOperation>? finished = null;
        for (int i = 0; i < _rebinds.Count;)
        {
            var operation = _rebinds[i];
            operation.Refresh();
            if (operation.Status == InputRebindStatus.Listening) { i++; continue; }
            (finished ??= new()).Add(operation);
            _rebinds.RemoveAt(i);
        }
        return finished;
    }
}

internal static class InputRebindDispatcher
{
    internal static void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
        InputSession session = InputSession.Current;
        var finished = session.TakeFinishedRebinds();
        if (finished is null) return;
        foreach (var operation in finished)
        {
            if (session.HasEnded) break;
            var invoker = new RebindInvoker(new(operation));
            session.Handlers.Dispatch(operation.Slot.User.Index, 0, InputHandlerEvent.RebindFinished, ref invoker);
        }
    }

    private readonly struct RebindInvoker(InputRebind rebind) : IInputHandlerInvoker
    {
        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputRebindHandler>)handler).Callback(in rebind);
    }
}
