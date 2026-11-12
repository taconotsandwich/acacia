using System.Buffers;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class SchemeChangedDispatcher
{
    internal static void Register(InputUser user, InputSchemeChangedHandler? callback) =>
        InputEventSubscription.Add(user.Index, InputHandlerEvent.SchemeChanged, callback);

    internal static void Unregister(InputUser user, InputSchemeChangedHandler? callback) =>
        InputEventSubscription.Remove(user.Index, InputHandlerEvent.SchemeChanged, callback);

    internal static unsafe void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
        InputHandlerTable table = InputSession.Current.Handlers;
        int count = NativeMethods.acacia_input_user_indices(IntPtr.Zero, 0);
        if (count <= 0) return;
        int[] users = ArrayPool<int>.Shared.Rent(count);
        List<ControlSchemeChanged>? changes = null;
        try
        {
            fixed (int* userPtr = users)
            {
                if (NativeMethods.acacia_input_user_indices((IntPtr)userPtr, count) != count)
                    throw new InvalidOperationException("Input users changed during scheme dispatch.");
            }
            for (int i = 0; i < count; i++)
                DrainUser(new InputUser(users[i]), ref changes);
        }
        finally
        {
            ArrayPool<int>.Shared.Return(users);
        }
        // Drain every user before callbacks: nested dispatch or a session ending
        // in one handler must not deliver the old batch to a new session.
        if (changes is not null)
            DispatchBatch(table, CollectionsMarshal.AsSpan(changes));
    }

    private static unsafe void DrainUser(InputUser user, ref List<ControlSchemeChanged>? changes)
    {
        int required = 0;
        int count = NativeMethods.acacia_input_drain_scheme_changes(
            user.Index, IntPtr.Zero, 0, IntPtr.Zero, 0, (IntPtr)(&required));
        if (count <= 0) return;
        SchemeChange[] records = new SchemeChange[count];
        byte[] utf8 = new byte[required];
        fixed (SchemeChange* recordPtr = records)
        fixed (byte* utf8Ptr = utf8)
        {
            int written = NativeMethods.acacia_input_drain_scheme_changes(
                user.Index, (IntPtr)recordPtr, records.Length, (IntPtr)utf8Ptr, utf8.Length, (IntPtr)(&required));
            if (written != records.Length || required != utf8.Length)
                throw new InvalidOperationException("Input scheme change batch changed during dispatch.");
        }
        changes ??= new List<ControlSchemeChanged>();
        for (int index = 0; index < records.Length; index++)
        {
            SchemeChange record = records[index];
            string previous = RuntimeReferenceGuards.StrictUtf8.GetString(utf8, record.PreviousOffset, record.PreviousLen);
            string current = RuntimeReferenceGuards.StrictUtf8.GetString(utf8, record.CurrentOffset, record.CurrentLen);
            changes.Add(new ControlSchemeChanged(user, ControlScheme.FromName(previous), ControlScheme.FromName(current)));
        }
    }

    internal static void DispatchBatch(ReadOnlySpan<ControlSchemeChanged> changes) =>
        DispatchBatch(InputSession.Current.Handlers, changes);

    private static void DispatchBatch(InputHandlerTable table, ReadOnlySpan<ControlSchemeChanged> changes)
    {
        foreach (ControlSchemeChanged change in changes)
        {
            var invoker = new SchemeInvoker(change);
            table.Dispatch(change.User.Index, 0, InputHandlerEvent.SchemeChanged, ref invoker);
        }
    }

    private readonly struct SchemeInvoker : IInputHandlerInvoker
    {
        private readonly ControlSchemeChanged _change;
        internal SchemeInvoker(ControlSchemeChanged change) => _change = change;
        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputSchemeChangedHandler>)handler).Callback(in _change);
    }
}
