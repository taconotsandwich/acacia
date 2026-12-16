namespace Acacia.Engine;

internal static partial class ScriptDispatchPacket
{
    private static int ValidateMethodArguments(
        ReadOnlySpan<byte> packet,
        ScriptDispatchControlRecord control,
        int cursor
    )
    {
        if (control.EntryCount != 1)
            throw new InvalidDataException("Method control must contain exactly one invocation.");
        ScriptDispatchMethodEntry entry = ScriptPacketWire.ReadDispatchMethodEntry(
            packet[checked((int)control.EntriesOffset)..]
        );
        if (entry.ArgumentsLength == 0)
            return cursor;
        if (entry.ArgumentsOffset != checked((uint)cursor))
            throw new InvalidDataException("Method arguments must immediately follow the target record.");
        if (entry.ArgumentsLength > (uint)(packet.Length - cursor))
            throw new InvalidDataException("Method arguments exceed the packet boundary.");
        int end = checked(cursor + (int)entry.ArgumentsLength);
        int alignedEnd = ScriptPacketWire.Align8(end);
        if (alignedEnd > packet.Length)
            throw new InvalidDataException("Method argument padding exceeds the packet boundary.");
        _ = packet.Slice(cursor, checked(alignedEnd - cursor));
        foreach (byte padding in packet[end..alignedEnd])
            if (padding != 0)
                throw new InvalidDataException("Method argument padding must be zero.");
        return alignedEnd;
    }

    private static Exception? DispatchMethod(ReadOnlySpan<byte> packet, ScriptDispatchControlRecord control)
    {
        ScriptDispatchMethodEntry entry = ScriptPacketWire.ReadDispatchMethodEntry(
            packet[checked((int)control.EntriesOffset)..]
        );
        byte[] arguments =
            entry.ArgumentsLength == 0
                ? Array.Empty<byte>()
                : packet.Slice(checked((int)entry.ArgumentsOffset), checked((int)entry.ArgumentsLength)).ToArray();
        return InvokeManagedEntry(
            nameof(ScriptBridge.InvokeMethod),
            entry.GcHandle,
            new MethodInvocation(entry, arguments),
            static call => ScriptBridge.InvokeMethod(call.Entry, call.Arguments)
        );
    }

    private readonly record struct MethodInvocation(ScriptDispatchMethodEntry Entry, byte[] Arguments);
}
