using System.Runtime.InteropServices;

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
            IntPtr.Zero,
            0,
            IntPtr.Zero,
            0,
            (IntPtr)(&payloadRequired));
        if (count <= 0) return;

        ActionEvent[] buffer = new ActionEvent[count];
        byte[] payload = payloadRequired > 0 ? new byte[payloadRequired] : Array.Empty<byte>();
        fixed (ActionEvent* ptr = buffer)
        {
            int written;
            if (payload.Length > 0)
            {
                fixed (byte* payloadPtr = payload)
                {
                    written = NativeMethods.acacia_input_drain_events_with_payloads(
                        (IntPtr)ptr,
                        count,
                        (IntPtr)payloadPtr,
                        payload.Length,
                        (IntPtr)(&payloadRequired));
                }
            }
            else
            {
                written = NativeMethods.acacia_input_drain_events_with_payloads(
                    (IntPtr)ptr,
                    count,
                    IntPtr.Zero,
                    0,
                    (IntPtr)(&payloadRequired));
            }
            count = Math.Min(count, Math.Max(0, written));
        }

        for (int i = 0; i < count; i++)
        {
            ActionEvent evt = buffer[i];
            if (_callbacks.TryGetValue(evt.ActionId, out var list))
            {
                Action<ActionEvent, ReadOnlyMemory<byte>>[] callbacks = list.ToArray();
                foreach (var cb in callbacks)
                    cb(evt, payload);
            }
        }
    }
}
