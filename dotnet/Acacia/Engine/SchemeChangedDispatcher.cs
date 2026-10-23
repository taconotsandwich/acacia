namespace Acacia.Engine;

/// <summary>One handler of <see cref="Input.SchemeChanged"/>.</summary>
internal sealed class SchemeChangedSubscription : InputHandler
{
    internal SchemeChangedSubscription(Action<ControlSchemeChanged> callback)
        : base(callback) => Callback = callback;

    internal Action<ControlSchemeChanged> Callback { get; }

    internal override Delegate Delegate => Callback;
}

/// <summary>Delivers the scheme changes of the previous frame to the session's scheme handlers.</summary>
internal static class SchemeChangedDispatcher
{
    // The scheme is global for now: its handlers sit under user 0, source 0.
    private const int SchemeUser = 0;
    private const ulong SchemeSource = 0UL;

    internal static void Register(Action<ControlSchemeChanged>? callback)
    {
        ArgumentNullException.ThrowIfNull(callback);
        InputSession.Current.Handlers.Add(
            SchemeUser, SchemeSource, InputHandlerEvent.SchemeChanged, new SchemeChangedSubscription(callback));
    }

    /// <summary>Removes the last subscription of <paramref name="callback"/>; a null callback is a no-op, as for any event.</summary>
    internal static void Unregister(Action<ControlSchemeChanged>? callback)
    {
        if (callback is null)
            return;
        InputSession.Current.Handlers.Remove(SchemeUser, SchemeSource, InputHandlerEvent.SchemeChanged, callback);
    }

    internal static unsafe void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
        int required = 0;
        int count = NativeMethods.acacia_input_drain_scheme_changes(
            0, IntPtr.Zero, 0, IntPtr.Zero, 0, (IntPtr)(&required));
        if (count <= 0) return;
        SchemeChange[] records = new SchemeChange[count];
        byte[] utf8 = new byte[required];
        fixed (SchemeChange* recordPtr = records)
        fixed (byte* utf8Ptr = utf8)
        {
            int written = NativeMethods.acacia_input_drain_scheme_changes(
                0, (IntPtr)recordPtr, records.Length, (IntPtr)utf8Ptr, utf8.Length, (IntPtr)(&required));
            if (written != records.Length || required != utf8.Length)
                throw new InvalidOperationException("Input scheme change batch changed during dispatch.");
        }
        ControlSchemeChanged[] changes = new ControlSchemeChanged[count];
        for (int index = 0; index < records.Length; index++)
        {
            SchemeChange record = records[index];
            string previous = InputGuards.StrictUtf8.GetString(utf8, record.PreviousOffset, record.PreviousLen);
            string current = InputGuards.StrictUtf8.GetString(utf8, record.CurrentOffset, record.CurrentLen);
            changes[index] = new ControlSchemeChanged(ControlScheme.FromName(previous), ControlScheme.FromName(current));
        }
        DispatchBatch(changes);
    }

    internal static void DispatchBatch(ReadOnlySpan<ControlSchemeChanged> changes)
    {
        InputHandlerTable table = InputSession.Current.Handlers;
        foreach (ControlSchemeChanged change in changes)
        {
            var invoker = new SchemeInvoker(change);
            table.Dispatch(SchemeUser, SchemeSource, InputHandlerEvent.SchemeChanged, ref invoker);
        }
    }

    private readonly struct SchemeInvoker : IInputHandlerInvoker
    {
        private readonly ControlSchemeChanged _change;

        internal SchemeInvoker(ControlSchemeChanged change) => _change = change;

        public void Invoke(InputHandler handler) => ((SchemeChangedSubscription)handler).Callback(_change);
    }
}
