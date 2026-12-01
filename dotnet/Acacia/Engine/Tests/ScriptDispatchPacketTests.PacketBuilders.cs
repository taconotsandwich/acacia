using System.Text;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptDispatchPacketTests {

    private static byte[] BuildLifecycleControls(
        params (ScriptDispatchControlKind Kind, ulong[] Handles)[] controls)
    {
        int entriesOffset = ScriptPacketWire.Align8(checked(
            ScriptPacketWire.HeaderSize +
            controls.Length * ScriptPacketWire.DispatchControlSize));
        int usedBytes = entriesOffset;
        foreach ((_, ulong[] handles) in controls)
        {
            usedBytes = ScriptPacketWire.Align8(checked(
                usedBytes + handles.Length * ScriptPacketWire.DispatchLifecycleEntrySize));
        }
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                checked((uint)controls.Length),
                ScriptPacketWire.HeaderSize,
                checked((uint)entriesOffset),
                checked((uint)(usedBytes - entriesOffset)),
                20,
                0,
                7));

        int cursor = entriesOffset;
        for (int controlIndex = 0; controlIndex < controls.Length; controlIndex++)
        {
            (ScriptDispatchControlKind kind, ulong[] handles) = controls[controlIndex];
            ScriptPacketWire.WriteDispatchControl(
                packet.AsSpan(
                    ScriptPacketWire.HeaderSize +
                    controlIndex * ScriptPacketWire.DispatchControlSize),
                new ScriptDispatchControlRecord(
                    kind,
                    checked((uint)cursor),
                    checked((uint)handles.Length),
                    1,
                    0));
            for (int entryIndex = 0; entryIndex < handles.Length; entryIndex++)
            {
                ScriptPacketWire.WriteDispatchLifecycleEntry(
                    packet.AsSpan(
                        cursor + entryIndex * ScriptPacketWire.DispatchLifecycleEntrySize),
                    new ScriptDispatchLifecycleEntry(
                        handles[entryIndex],
                        checked(AttachmentEntityBits + (ulong)entryIndex),
                        1));
            }
            cursor = ScriptPacketWire.Align8(checked(
                cursor + handles.Length * ScriptPacketWire.DispatchLifecycleEntrySize));
        }
        return packet;
    }

    private static ulong RegisterManagedType<T>(T script) where T : AcaciaScript, new()
    {
        Type type = typeof(T);
        string name = type.FullName ?? type.Name;
        ulong typeId = System.IO.Hashing.XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(name));
        if (typeId == 0)
            typeId = 1;
        ScriptRuntime.RegisterManagedScriptFactory<T>(
            typeId,
            script.ScriptLayoutId,
            name,
            0,
            static () => new T());
        return typeId;
    }

    private static byte[] BuildAttachmentControls(
        ulong gcHandle,
        ulong typeId,
        ulong attachmentIdentity,
        bool includeLifecycle,
        bool enabled = true)
    {
        int controlCount = includeLifecycle ? 3 : 1;
        int entriesOffset = ScriptPacketWire.Align8(
            ScriptPacketWire.HeaderSize + controlCount * ScriptPacketWire.DispatchControlSize);
        int awakeOffset = checked(entriesOffset + ScriptPacketWire.DispatchAttachmentEntrySize);
        int enableOffset = checked(awakeOffset + ScriptPacketWire.DispatchLifecycleEntrySize);
        int usedBytes = includeLifecycle
            ? checked(enableOffset + ScriptPacketWire.DispatchLifecycleEntrySize)
            : checked(entriesOffset + ScriptPacketWire.DispatchAttachmentEntrySize);
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                checked((uint)controlCount),
                ScriptPacketWire.HeaderSize,
                checked((uint)entriesOffset),
                checked((uint)(usedBytes - entriesOffset)),
                19,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.BindAttachment,
                checked((uint)entriesOffset),
                1,
                1,
                0));
        ScriptPacketWire.WriteDispatchAttachmentEntry(
            packet.AsSpan(entriesOffset),
            new ScriptDispatchAttachmentEntry(
                gcHandle,
                AttachmentEntityBits,
                typeId,
                attachmentIdentity,
                enabled ? (byte)1 : (byte)0));
        if (!includeLifecycle)
            return packet;

        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Awake,
                checked((uint)awakeOffset),
                1,
                1,
                0));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize + 2 * ScriptPacketWire.DispatchControlSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Enable,
                checked((uint)enableOffset),
                1,
                1,
                0));
        var lifecycle = new ScriptDispatchLifecycleEntry(
            gcHandle,
            AttachmentEntityBits,
            typeId);
        ScriptPacketWire.WriteDispatchLifecycleEntry(packet.AsSpan(awakeOffset), lifecycle);
        ScriptPacketWire.WriteDispatchLifecycleEntry(packet.AsSpan(enableOffset), lifecycle);
        return packet;
    }

    private static byte[] BuildEntityDestroyedControl(ulong entityBits)
    {
        const int usedBytes = ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize;
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                usedBytes,
                0,
                1,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                17,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.EntityDestroyed,
                0,
                0,
                1,
                entityBits));
        return packet;
    }

    private static byte[] BuildUpdatePhase(
        ReadOnlySpan<ulong> handles,
        ScriptDispatchEntryFlags flags = ScriptDispatchEntryFlags.Invoke)
    {
        int entriesOffset = ScriptPacketWire.Align8(
            ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize);
        int usedBytes = checked(
            entriesOffset + handles.Length * ScriptPacketWire.DispatchPhaseEntrySize);
        var packet = new byte[usedBytes];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchPhase,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                1,
                ScriptPacketWire.HeaderSize,
                checked((uint)entriesOffset),
                checked((uint)(handles.Length * ScriptPacketWire.DispatchPhaseEntrySize)),
                18,
                0,
                7));
        ScriptPacketWire.WriteDispatchPhase(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            new ScriptDispatchPhaseRecord(
                ScriptDispatchPhase.Update,
                checked((uint)entriesOffset),
                checked((uint)handles.Length),
                1,
                1f / 60f));
        for (int index = 0; index < handles.Length; index++)
        {
            ScriptPacketWire.WriteDispatchPhaseEntry(
                packet.AsSpan(
                    entriesOffset + index * ScriptPacketWire.DispatchPhaseEntrySize,
                    ScriptPacketWire.DispatchPhaseEntrySize),
                new ScriptDispatchPhaseEntry(
                    handles[index],
                    checked(0x0000000100000001UL + (ulong)index),
                    1,
                    flags));
        }
        return packet;
    }

    private static unsafe uint Invoke(byte[] packet)
    {
        fixed (byte* pointer = packet)
            return ScriptDispatchPacket.Invoke((nint)pointer, checked((uint)packet.Length));
    }

    private static void AssertInvalidPacket(byte[] packet)
    {
        uint returned = Invoke(packet);
        ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, returned);
        Assert.Equal(ScriptPacketStatus.InvalidPacket, response.Status);
        Assert.Equal(ScriptPacketFlags.Response, response.Flags);
        Assert.NotEqual(0U, response.PayloadLength);
    }

    private static ulong HandleBits(RuntimeGCHandle handle) =>
        unchecked((ulong)RuntimeGCHandle.ToIntPtr(handle).ToInt64());
}
