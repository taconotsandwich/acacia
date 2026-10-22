using System.Buffers;

namespace Acacia.Engine;

/// <summary>Routes native input action events to registered managed callbacks each frame, per user.</summary>
internal static class InputCallbackDispatcher
{
    private static readonly Dictionary<(int User, ulong Action), List<Action<ActionEvent, ReadOnlyMemory<byte>>>> _callbacks = new();

    // How many actions of each user have callbacks, so a frame drains only the
    // users someone listens to.
    private static readonly Dictionary<int, int> _userActionCounts = new();

    internal static void Register(int user, ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        if (!_callbacks.TryGetValue((user, actionId), out var list))
        {
            list = new List<Action<ActionEvent, ReadOnlyMemory<byte>>>();
            _callbacks[(user, actionId)] = list;
            _userActionCounts[user] = _userActionCounts.GetValueOrDefault(user) + 1;
        }
        list.Add(callback);
    }

    internal static void Unregister(int user, ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        if (!_callbacks.TryGetValue((user, actionId), out var list))
            return;
        list.Remove(callback);
        if (list.Count > 0)
            return;
        _callbacks.Remove((user, actionId));
        int remaining = _userActionCounts[user] - 1;
        if (remaining == 0)
            _userActionCounts.Remove(user);
        else
            _userActionCounts[user] = remaining;
    }

    internal static void ResetForPlayExit()
    {
        _callbacks.Clear();
        _userActionCounts.Clear();
    }

    internal static void DrainAndDispatch()
    {
        int userCount = _userActionCounts.Count;
        if (userCount == 0) return;

        // A pooled, sorted snapshot: users drain in index order, and handlers
        // may subscribe or unsubscribe while it runs.
        int[] users = ArrayPool<int>.Shared.Rent(userCount);
        try
        {
            _userActionCounts.Keys.CopyTo(users, 0);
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

            var payloadMemory = new ReadOnlyMemory<byte>(payload, 0, payloadLength);
            for (int i = 0; i < count; i++)
                Dispatch(user, events[i], payloadMemory);
        }
        finally
        {
            ArrayPool<ActionEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(payload);
        }
    }

    private static void Dispatch(int user, ActionEvent evt, ReadOnlyMemory<byte> payload)
    {
        if (!_callbacks.TryGetValue((user, evt.ActionId), out var list))
            return;

        // A pooled snapshot, so handlers may subscribe and unsubscribe while it runs.
        int count = list.Count;
        Action<ActionEvent, ReadOnlyMemory<byte>>[] callbacks =
            ArrayPool<Action<ActionEvent, ReadOnlyMemory<byte>>>.Shared.Rent(count);
        try
        {
            list.CopyTo(callbacks);
            for (int i = 0; i < count; i++)
                callbacks[i](evt, payload);
        }
        finally
        {
            ArrayPool<Action<ActionEvent, ReadOnlyMemory<byte>>>.Shared.Return(callbacks, clearArray: true);
        }
    }
}
