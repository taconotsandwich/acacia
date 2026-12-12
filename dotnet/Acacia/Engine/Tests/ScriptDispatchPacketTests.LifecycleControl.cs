namespace Acacia.Engine.Tests;

public sealed partial class ScriptDispatchPacketTests
{
    private static byte[] BuildLifecycleControl(
        ulong gcHandle,
        int entryOffset,
        int usedBytes,
        int payloadOffset,
        int payloadLength)
    {
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                1,
                ScriptPacketWire.HeaderSize,
                checked((uint)payloadOffset),
                checked((uint)payloadLength),
                11,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Awake,
                checked((uint)entryOffset),
                1,
                1,
                0));
        ScriptPacketWire.WriteDispatchLifecycleEntry(
            packet.AsSpan(entryOffset),
            new ScriptDispatchLifecycleEntry(gcHandle, 1, 1));
        return packet;
    }

    private static byte[] BuildLifecycleControlBatch(
        ScriptDispatchControlKind kind,
        params ulong[] handles)
    {
        int entriesOffset = ScriptPacketWire.Align8(
            ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize);
        int usedBytes = checked(
            entriesOffset + handles.Length * ScriptPacketWire.DispatchLifecycleEntrySize);
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                1,
                ScriptPacketWire.HeaderSize,
                checked((uint)entriesOffset),
                checked((uint)(usedBytes - entriesOffset)),
                12,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(
                kind,
                checked((uint)entriesOffset),
                checked((uint)handles.Length),
                1,
                0));
        for (int index = 0; index < handles.Length; index++)
        {
            ScriptPacketWire.WriteDispatchLifecycleEntry(
                packet.AsSpan(
                    entriesOffset + index * ScriptPacketWire.DispatchLifecycleEntrySize),
                new ScriptDispatchLifecycleEntry(
                    handles[index],
                    checked(AttachmentEntityBits + (ulong)index),
                    1));
        }
        return packet;
    }
}
