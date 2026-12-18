using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class InputIntentReads
{
    private delegate int ReadNative(IntPtr entries, int capacity, IntPtr payload, int payloadCapacity, IntPtr required);

    internal static int History(int user, ulong action, Span<InputIntent> destination, double window) =>
        Read(destination, (entries, capacity, payload, payloadCapacity, required) =>
            NativeMethods.acacia_input_read_history_with_payloads(
                user,
                action,
                window,
                entries,
                capacity,
                payload,
                payloadCapacity,
                required
            )
        );

    internal static int Trace(int user, ulong since, Span<InputIntent> destination) =>
        Read(destination, (entries, capacity, payload, payloadCapacity, required) =>
            NativeMethods.acacia_input_read_trace_with_payloads(
                user,
                since,
                entries,
                capacity,
                payload,
                payloadCapacity,
                required
            )
        );

    private static unsafe int Read(Span<InputIntent> destination, ReadNative read)
    {
        int payloadRequired = 0;
        int count = read(IntPtr.Zero, 0, IntPtr.Zero, 0, (IntPtr)(&payloadRequired));
        if (count < 0 || payloadRequired < 0)
            throw new InvalidOperationException("Input intent size read failed.");
        if (count == 0 || destination.Length == 0)
            return count;
        int capacity = Math.Min(count, destination.Length);
        var entries = new IntentEntry[capacity];
        var payload = new byte[payloadRequired];
        fixed (IntentEntry* entriesPtr = entries)
        fixed (byte* payloadPtr = payload)
        {
            int readCount = read(
                (IntPtr)entriesPtr,
                capacity,
                (IntPtr)payloadPtr,
                payload.Length,
                (IntPtr)(&payloadRequired)
            );
            if (readCount != count || payloadRequired < 0 || payloadRequired > payload.Length)
                throw new InvalidOperationException("Input intent history changed during the read.");
        }
        for (int i = 0; i < capacity; i++)
            destination[i] = new InputIntent(entries[i], payload);
        return count;
    }
}
