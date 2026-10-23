using System.Buffers;

namespace Acacia.Engine;

/// <summary>One handler subscribed to one event of one user's action.</summary>
internal abstract class InputActionSubscription : InputHandler
{
    protected InputActionSubscription(Delegate handler)
        : base(handler)
    {
    }

    internal abstract void Invoke(in ActionEvent evt, ReadOnlySpan<byte> payload);
}

internal sealed class InputActionSubscription<T> : InputActionSubscription
{
    private readonly InputAction<T> _action;
    private readonly InputActionHandler<T> _handler;

    internal InputActionSubscription(InputAction<T> action, InputActionHandler<T> handler)
        : base(handler)
    {
        _action = action;
        _handler = handler;
    }

    internal override Delegate Delegate => _handler;

    internal override void Invoke(in ActionEvent evt, ReadOnlySpan<byte> payload)
    {
        var context = new InputActionContext<T>(_action, new InputActionContext(_action.Untyped, evt, payload));
        _handler(in context);
    }
}

/// <summary>Routes drained native action events to the handlers of each user's action events, once per frame.</summary>
internal static class InputCallbackDispatcher
{
    internal static void Subscribe<T>(InputAction<T> action, InputHandlerEvent kind, InputActionHandler<T>? handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        ulong id = action.RequireId();
        InputSession.Current.Handlers.Add(action.User.Index, id, kind, new InputActionSubscription<T>(action, handler));
    }

    /// <summary>Removes the last subscription of <paramref name="handler"/>; a default handle or a null handler is a no-op, as for any event.</summary>
    internal static void Unsubscribe<T>(InputAction<T> action, InputHandlerEvent kind, InputActionHandler<T>? handler)
    {
        int user = action.User.Index;
        ulong id = action.Untyped.Id;
        if (handler is null || id == 0UL || user < 0)
            return;
        InputSession.Current.Handlers.Remove(user, id, kind, handler);
    }

    internal static void DrainAndDispatch()
    {
        InputHandlerTable table = InputSession.Current.Handlers;
        Dictionary<int, int>.KeyCollection actionUsers = table.ActionUsers;
        int userCount = actionUsers.Count;
        if (userCount == 0) return;

        // A pooled, sorted snapshot: users drain in index order, and handlers
        // may subscribe or unsubscribe while it runs.
        int[] users = ArrayPool<int>.Shared.Rent(userCount);
        try
        {
            actionUsers.CopyTo(users, 0);
            Array.Sort(users, 0, userCount);
            for (int i = 0; i < userCount; i++)
                DrainUser(table, users[i]);
        }
        finally
        {
            ArrayPool<int>.Shared.Return(users);
        }
    }

    private static unsafe void DrainUser(InputHandlerTable table, int user)
    {
        int payloadRequired = 0;
        int count = NativeMethods.acacia_input_drain_events_with_payloads(
            user, IntPtr.Zero,
            0,
            IntPtr.Zero,
            0,
            (IntPtr)(&payloadRequired));
        if (count <= 0) return;
        int payloadLength = Math.Max(payloadRequired, 0);

        // Pooled, so a steady frame allocates nothing; rented per call, so a
        // handler that dispatches again does not overwrite the outer frame.
        ActionEvent[] events = ArrayPool<ActionEvent>.Shared.Rent(count);
        byte[] payload = ArrayPool<byte>.Shared.Rent(payloadLength);
        try
        {
            fixed (ActionEvent* eventsPtr = events)
            fixed (byte* payloadPtr = payload)
            {
                int written = NativeMethods.acacia_input_drain_events_with_payloads(
                    user, (IntPtr)eventsPtr,
                    count,
                    payloadLength > 0 ? (IntPtr)payloadPtr : IntPtr.Zero,
                    payloadLength,
                    (IntPtr)(&payloadRequired));
                count = Math.Min(count, Math.Max(0, written));
            }

            // The drain lists a frame's phase records before its Actuated
            // records, so phase handlers run first.
            for (int i = 0; i < count; i++)
            {
                if (!TryKind(in events[i], out InputHandlerEvent kind))
                    continue;
                var invoker = new ActionInvoker(events[i], payload, payloadLength);
                table.Dispatch(user, events[i].ActionId, kind, ref invoker);
            }
        }
        finally
        {
            ArrayPool<ActionEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(payload);
        }
    }

    /// <summary>A record is Actuated when its flag is set, else its phase; Waiting records are not delivered.</summary>
    private static bool TryKind(in ActionEvent evt, out InputHandlerEvent kind)
    {
        if (evt.IsActuated != 0)
            kind = InputHandlerEvent.Actuated;
        else if (evt.Phase == ActionPhase.Started)
            kind = InputHandlerEvent.Started;
        else if (evt.Phase == ActionPhase.Performed)
            kind = InputHandlerEvent.Performed;
        else if (evt.Phase == ActionPhase.Canceled)
            kind = InputHandlerEvent.Canceled;
        else
        {
            kind = default;
            return false;
        }
        return true;
    }

    private readonly struct ActionInvoker : IInputHandlerInvoker
    {
        private readonly ActionEvent _event;
        private readonly byte[] _payload;
        private readonly int _payloadLength;

        internal ActionInvoker(ActionEvent evt, byte[] payload, int payloadLength)
        {
            _event = evt;
            _payload = payload;
            _payloadLength = payloadLength;
        }

        public void Invoke(InputHandler handler) =>
            ((InputActionSubscription)handler).Invoke(in _event, new ReadOnlySpan<byte>(_payload, 0, _payloadLength));
    }
}
