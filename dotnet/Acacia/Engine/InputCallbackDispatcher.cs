using System.Buffers;

namespace Acacia.Engine;

/// <summary>Routes native input action events to registered managed callbacks each frame.</summary>
internal static class InputCallbackDispatcher
{
    private static readonly Dictionary<ulong, List<Action<ActionEvent, ReadOnlyMemory<byte>>>> _callbacks = new();

    internal static void Register(ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        if (!_callbacks.TryGetValue(actionId, out var list))
        {
            list = new List<Action<ActionEvent, ReadOnlyMemory<byte>>>();
            _callbacks[actionId] = list;
        }
        list.Add(callback);
    }

    internal static void Unregister(ulong actionId, Action<ActionEvent, ReadOnlyMemory<byte>> callback)
    {
        if (_callbacks.TryGetValue(actionId, out var list))
        {
            list.Remove(callback);
            if (list.Count == 0)
                _callbacks.Remove(actionId);
        }
    }

    internal static void UnregisterAll(ulong actionId)
    {
        _callbacks.Remove(actionId);
    }

    internal static void ResetForPlayExit() => _callbacks.Clear();

    internal static unsafe void DrainAndDispatch()
    {
        if (_callbacks.Count == 0) return;

        int payloadRequired = 0;
        int count = NativeMethods.acacia_input_drain_events_with_payloads(
            0, IntPtr.Zero,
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
                fixed (byte* payloadPtr = payload)
                {
                    written = NativeMethods.acacia_input_drain_events_with_payloads(
                        0, (IntPtr)ptr,
                        count,
                        (IntPtr)payloadPtr,
                        payload.Length,
                        (IntPtr)(&payloadRequired));
                }
            }
            else
            {
                written = NativeMethods.acacia_input_drain_events_with_payloads(
                    0, (IntPtr)ptr,
                    count,
                    payloadLength > 0 ? (IntPtr)payloadPtr : IntPtr.Zero,
                    payloadLength,
                    (IntPtr)(&payloadRequired));
                count = Math.Min(count, Math.Max(0, written));
            }

            var payloadMemory = new ReadOnlyMemory<byte>(payload, 0, payloadLength);
            for (int i = 0; i < count; i++)
                Dispatch(events[i], payloadMemory);
        }
        finally
        {
            ArrayPool<ActionEvent>.Shared.Return(events);
            ArrayPool<byte>.Shared.Return(payload);
        }
    }

    private static void Dispatch(ActionEvent evt, ReadOnlyMemory<byte> payload)
    {
        if (!_callbacks.TryGetValue(evt.ActionId, out var list))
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
