using System.Buffers.Binary;
using System.Reflection;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptDispatchPacketTests {

    [Fact]
    public void ControlPacketRejectsTooManyEntriesInOneControl()
    {
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                128,
                0,
                1,
                ScriptPacketWire.HeaderSize,
                96,
                32,
                13,
                0,
                7));
        BinaryPrimitives.WriteUInt16LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            (ushort)ScriptDispatchControlKind.Awake);
        BinaryPrimitives.WriteUInt32LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize + 8),
            96);
        BinaryPrimitives.WriteUInt32LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize + 12),
            ScriptPacketWire.MaxPhaseEntries + 1U);
        BinaryPrimitives.WriteUInt64LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize + 16),
            1);

        AssertInvalidPacket(packet);
    }

    [Fact]
    public void MalformedLateControlDoesNotExecuteEarlierLifecycleControl()
    {
        DispatchPacketCountingScript.AwakeCount = 0;
        ulong handle = MarshalHelper.Alloc(new DispatchPacketCountingScript());
        try
        {
            var packet = new byte[Capacity];
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    ScriptPacketOpcode.DispatchControl,
                    ScriptPacketFlags.None,
                    ScriptPacketStatus.Ok,
                    176,
                    0,
                    2,
                    ScriptPacketWire.HeaderSize,
                    128,
                    48,
                    15,
                    0,
                    7));
            ScriptPacketWire.WriteDispatchControl(
                packet.AsSpan(64),
                new ScriptDispatchControlRecord(
                    ScriptDispatchControlKind.Awake,
                    128,
                    1,
                    1,
                    0));
            ScriptPacketWire.WriteDispatchControl(
                packet.AsSpan(96),
                new ScriptDispatchControlRecord(
                    ScriptDispatchControlKind.Awake,
                    152,
                    1,
                    1,
                    0));
            ScriptPacketWire.WriteDispatchLifecycleEntry(
                packet.AsSpan(128),
                new ScriptDispatchLifecycleEntry(handle, 1, 1));
            ScriptPacketWire.WriteDispatchLifecycleEntry(
                packet.AsSpan(152),
                new ScriptDispatchLifecycleEntry(handle, 1, 1));
            BinaryPrimitives.WriteUInt64LittleEndian(packet.AsSpan(152), 0);

            AssertInvalidPacket(packet);
            Assert.Equal(0, DispatchPacketCountingScript.AwakeCount);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void ControlsRejectMixedDispatchSerialsBeforeEffects()
    {
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                128,
                0,
                2,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                16,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(64),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.BeginFrame,
                0,
                0,
                1,
                0));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(96),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.EndFrame,
                0,
                0,
                2,
                0));

        AssertInvalidPacket(packet);
    }

    [Fact]
    public unsafe void EntityDestroyedControlPurgesNativeComponentCache()
    {
        NativeComponentCache.ClearForTests();
        var entity = new Entity { Bits = 0x0000000100000001UL };
        var cached = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        byte[] packet = BuildEntityDestroyedControl(entity.Bits);

        Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
        Assert.Equal((0, 0), NativeComponentCache.CountsForTests());

        var recreated = NativeComponentCache.GetOrCreate(
            entity,
            ManagedComponentKind.Rigidbody3D,
            () => new Rigidbody3D(new EntityRef(entity)));
        Assert.NotSame(cached, recreated);
    }

    [Fact]
    public void EntityDestroyedControlRejectsZeroEntityContext()
    {
        byte[] packet = BuildEntityDestroyedControl(1);
        BinaryPrimitives.WriteUInt64LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize + 24),
            0);

        AssertInvalidPacket(packet);
    }

    [Fact]
    public unsafe void MalformedHigherEpochBodyDoesNotPoisonLaterValidDispatch()
    {
        ScriptOwnerCache.EvictAll();
        ulong handle = MarshalHelper.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] malformed = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);
            BinaryPrimitives.WriteUInt64LittleEndian(malformed.AsSpan(56), 99);
            malformed[ScriptPacketWire.HeaderSize + 2] = 1;

            AssertInvalidPacket(malformed);

            byte[] valid = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(valid));

            FieldInfo epochField = typeof(ScriptOwnerCache).GetField(
                "s_storageEpoch",
                BindingFlags.NonPublic | BindingFlags.Static)!;
            Assert.Equal(7UL, Assert.IsType<ulong>(epochField.GetValue(null)));
        }
        finally
        {
            MarshalHelper.Free(handle);
            ScriptOwnerCache.EvictAll();
        }
    }

    [Fact]
    public void UpdatePhaseDispatchesThousandsOfManagedScripts()
    {
        const int scriptCount = 8_192;
        var handles = new ulong[scriptCount];
        DispatchPacketUpdateStressScript.UpdateCount = 0;
        try
        {
            for (int index = 0; index < handles.Length; index++)
                handles[index] = MarshalHelper.Alloc(new DispatchPacketUpdateStressScript());
            byte[] packet = BuildUpdatePhase(handles);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
            Assert.Equal(scriptCount, DispatchPacketUpdateStressScript.UpdateCount);
            Assert.Null(AcaciaScript.Current);
        }
        finally
        {
            foreach (ulong handle in handles)
                MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void UpdatePhaseAllocatesNothingPerDispatchedScript()
    {
        // A packet may cost a fixed amount; doubling its scripts must not add to it.
        long single = MeasureUpdatePhaseAllocation(256);
        long doubled = MeasureUpdatePhaseAllocation(512);

        Assert.Equal(single, doubled);
    }

    private static long MeasureUpdatePhaseAllocation(int scriptCount)
    {
        const int warmFrames = 8;
        const int measuredFrames = 16;
        var handles = new ulong[scriptCount];
        DispatchPacketUpdateStressScript.UpdateCount = 0;
        try
        {
            for (int index = 0; index < handles.Length; index++)
                handles[index] = MarshalHelper.Alloc(new DispatchPacketUpdateStressScript());
            var packets = new byte[warmFrames + measuredFrames][];
            for (int frame = 0; frame < packets.Length; frame++)
                packets[frame] = BuildUpdatePhase(handles);

            // Warm the JIT and the dispatch path with real frames.
            for (int frame = 0; frame < warmFrames; frame++)
                Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packets[frame]));

            long before = GC.GetAllocatedBytesForCurrentThread();
            for (int frame = warmFrames; frame < packets.Length; frame++)
                Invoke(packets[frame]);
            long allocated = GC.GetAllocatedBytesForCurrentThread() - before;

            Assert.Equal(scriptCount * packets.Length, DispatchPacketUpdateStressScript.UpdateCount);
            return allocated;
        }
        finally
        {
            foreach (ulong handle in handles)
                MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void UpdatePhaseCompletesEveryStartBeforeAnyUpdate()
    {
        DispatchPacketStartUpdateOrderScript.Calls.Clear();
        ulong[] handles =
        [
            MarshalHelper.Alloc(new DispatchPacketStartUpdateOrderScript { Name = "A" }),
            MarshalHelper.Alloc(new DispatchPacketStartUpdateOrderScript { Name = "B" }),
        ];
        try
        {
            byte[] packet = BuildUpdatePhase(
                handles,
                ScriptDispatchEntryFlags.Start | ScriptDispatchEntryFlags.Invoke);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
            Assert.Equal(
                ["A.Start", "B.Start", "A.Update", "B.Update"],
                DispatchPacketStartUpdateOrderScript.Calls);
        }
        finally
        {
            foreach (ulong handle in handles)
                MarshalHelper.Free(handle);
        }
    }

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
