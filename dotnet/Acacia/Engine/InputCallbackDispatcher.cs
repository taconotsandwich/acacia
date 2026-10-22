using System.Buffers;

namespace Acacia.Engine;

/// <summary>The action events a handle raises.</summary>
internal enum InputActionEvent : byte
{
    Started,
    Performed,
    Canceled,
    Actuated,
}

/// <summary>One handler subscribed to one event of one user's action.</summary>
internal abstract class InputActionSubscription
{
    /// <summary>Set when the handler is removed, so a dispatch already running skips it.</summary>
    internal bool Removed;

    internal abstract Delegate Handler { get; }

    internal abstract void Invoke(in ActionEvent evt, ReadOnlySpan<byte> payload);
}

internal sealed class InputActionSubscription<T> : InputActionSubscription
{
    private readonly InputAction<T> _action;
    private readonly InputActionHandler<T> _handler;

    internal InputActionSubscription(InputAction<T> action, InputActionHandler<T> handler)
    {
        _action = action;
        _handler = handler;
    }

    internal override Delegate Handler => _handler;

    internal override void Invoke(in ActionEvent evt, ReadOnlySpan<byte> payload)
    {
        var context = new InputActionContext<T>(_action, new InputActionContext(_action.Untyped, evt, payload));
        _handler(in context);
    }
}

/// <summary>Routes drained native action events to the handlers of each user's action events, once per frame.</summary>
internal static class InputCallbackDispatcher
{
    private static readonly Dictionary<(int User, ulong Action, InputActionEvent Event), List<InputActionSubscription>> _handlers = new();

    // How many (action, event) entries of each user have handlers, so a frame
    // drains only the users someone listens to.
    private static readonly Dictionary<int, int> _userEntryCounts = new();

    internal static void Subscribe<T>(InputAction<T> action, InputActionEvent kind, InputActionHandler<T>? handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        ulong id = action.RequireId();
        int user = action.User.Index;
        if (!_handlers.TryGetValue((user, id, kind), out var list))
        {
            list = new List<InputActionSubscription>();
            _handlers[(user, id, kind)] = list;
            _userEntryCounts[user] = _userEntryCounts.GetValueOrDefault(user) + 1;
        }
        list.Add(new InputActionSubscription<T>(action, handler));
    }

    /// <summary>Removes the last subscription of <paramref name="handler"/>; a default handle or a null handler is a no-op, as for any event.</summary>
    internal static void Unsubscribe<T>(InputAction<T> action, InputActionEvent kind, InputActionHandler<T>? handler)
    {
        int user = action.User.Index;
        ulong id = action.Untyped.Id;
        if (handler is null || id == 0UL || user < 0)
            return;
        var key = (user, id, kind);
        if (!_handlers.TryGetValue(key, out var list))
            return;
        for (int i = list.Count - 1; i >= 0; i--)
        {
            if (!list[i].Handler.Equals(handler))
                continue;
            list[i].Removed = true;
            list.RemoveAt(i);
            break;
        }
        if (list.Count > 0)
            return;
        _handlers.Remove(key);
        int remaining = _userEntryCounts[user] - 1;
        if (remaining == 0)
            _userEntryCounts.Remove(user);
        else
            _userEntryCounts[user] = remaining;
    }

    internal static void ResetForPlayExit()
    {
        foreach (List<InputActionSubscription> list in _handlers.Values)
        {
            foreach (InputActionSubscription subscription in list)
                subscription.Removed = true;
        }
        _handlers.Clear();
        _userEntryCounts.Clear();
    }

    internal static void DrainAndDispatch()
    {
        int userCount = _userEntryCounts.Count;
        if (userCount == 0) return;

        // A pooled, sorted snapshot: users drain in index order, and handlers
        // may subscribe or unsubscribe while it runs.
        int[] users = ArrayPool<int>.Shared.Rent(userCount);
        try
        {
            _userEntryCounts.Keys.CopyTo(users, 0);
            Array.Sort(users, 0, userCount);
            for (int i = 0; i < userCount; i++)
                DrainUser(users[i]);
        }
        finally
        {
            ArrayPool<int>.Shared.Return(users);
        }
    }

    private static unsafe void DrainUser(int user)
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
                Dispatch(user, in events[i], new ReadOnlySpan<byte>(payload, 0, payloadLength));
        }
        finally
        {
            ArrayPool<ActionEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(payload);
        }
    }

    private static void Dispatch(int user, in ActionEvent evt, ReadOnlySpan<byte> payload)
    {
        InputActionEvent kind;
        if (evt.IsActuated != 0)
            kind = InputActionEvent.Actuated;
        else if (evt.Phase == ActionPhase.Started)
            kind = InputActionEvent.Started;
        else if (evt.Phase == ActionPhase.Performed)
            kind = InputActionEvent.Performed;
        else if (evt.Phase == ActionPhase.Canceled)
            kind = InputActionEvent.Canceled;
        else
            return;
        if (!_handlers.TryGetValue((user, evt.ActionId, kind), out var list))
            return;

        // A pooled snapshot: a handler added while it runs first sees the next
        // event, and one removed while it runs is skipped at once.
        int count = list.Count;
        InputActionSubscription[] subscriptions = ArrayPool<InputActionSubscription>.Shared.Rent(count);
        try
        {
            list.CopyTo(subscriptions);
            for (int i = 0; i < count; i++)
            {
                InputActionSubscription subscription = subscriptions[i];
                if (!subscription.Removed)
                    subscription.Invoke(in evt, payload);
            }
        }
        finally
        {
            ArrayPool<InputActionSubscription>.Shared.Return(subscriptions, clearArray: true);
        }
    }
}
