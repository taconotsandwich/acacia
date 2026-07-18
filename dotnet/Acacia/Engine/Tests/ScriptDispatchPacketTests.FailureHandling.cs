using System.Buffers.Binary;
using System.Reflection;
using System.Text;
using Acacia.Engine;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptDispatchPacketTests {

    [Fact]
    public unsafe void OverlayEndExceptionIsContainedAsInternalResponse()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        ScriptDispatchPacket.OverlayEndForTests = static () =>
            throw new InvalidOperationException("injected overlay end failure");
        try
        {
            byte[] packet = BuildLifecycleControl(
                HandleBits(handle),
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
            string detail = new UTF8Encoding(false, true).GetString(
                packet,
                checked((int)response.PayloadOffset),
                checked((int)response.PayloadLength));

            Assert.Equal((uint)ScriptPacketStatus.Internal, returned);
            Assert.Equal(ScriptPacketStatus.Internal, response.Status);
            Assert.Equal(
                ScriptPacketFlags.Response | ScriptPacketFlags.Fatal,
                response.Flags);
            Assert.Contains("injected overlay end failure", detail);
        }
        finally
        {
            ScriptDispatchPacket.OverlayEndForTests = static () => { };
            handle.Free();
        }
    }

    [Fact]
    public void ThrowingDestroyStillClearsCurrentAndFreesHandle()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketThrowingDestroyScript());
        PlayModeRuntime.TrackGCHandle(handle);
        byte[] packet = BuildLifecycleControl(
            handle,
            CanonicalEntryOffset,
            CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
            CanonicalEntryOffset,
            ScriptPacketWire.DispatchLifecycleEntrySize);
        BinaryPrimitives.WriteUInt16LittleEndian(
            packet.AsSpan(ScriptPacketWire.HeaderSize),
            (ushort)ScriptDispatchControlKind.Destroy);

        uint returned = Invoke(packet);
        ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

        Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
        Assert.Equal(ScriptPacketStatus.Ok, response.Status);
        Assert.Null(AcaciaScript.Current);
        Assert.Null(MarshalHelper.GetBehaviour(handle));
    }

    [Fact]
    public void ThrowingDestroyDoesNotSkipLaterHandleRelease()
    {
        ulong throwingHandle = MarshalHelper.Alloc(new DispatchPacketThrowingDestroyScript());
        ulong callbackFreeHandle = MarshalHelper.Alloc(new DispatchPacketAttachmentOnlyScript());
        PlayModeRuntime.TrackGCHandle(throwingHandle);
        PlayModeRuntime.TrackGCHandle(callbackFreeHandle);
        byte[] packet = BuildLifecycleControlBatch(
            ScriptDispatchControlKind.Destroy,
            throwingHandle,
            callbackFreeHandle);

        uint returned = Invoke(packet);
        ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

        Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
        Assert.Equal(ScriptPacketStatus.Ok, response.Status);
        Assert.Null(AcaciaScript.Current);
        Assert.Null(MarshalHelper.GetBehaviour(throwingHandle));
        Assert.Null(MarshalHelper.GetBehaviour(callbackFreeHandle));
    }

    [Fact]
    public void FatalTeardownContinuesEveryRemainingDestroyAndPreservesFirstFatal()
    {
        ulong disableHandle = MarshalHelper.Alloc(new DispatchPacketFatalDisableScript());
        ulong fatalDestroyHandle = MarshalHelper.Alloc(new DispatchPacketFatalDestroyScript());
        ulong sameControlHandle = MarshalHelper.Alloc(new DispatchPacketAttachmentOnlyScript());
        ulong laterControlHandle = MarshalHelper.Alloc(new DispatchPacketCountingScript());
        ulong[] handles =
        [
            disableHandle,
            fatalDestroyHandle,
            sameControlHandle,
            laterControlHandle,
        ];
        foreach (ulong handle in handles)
            PlayModeRuntime.TrackGCHandle(handle);
        DispatchPacketFatalDestroyScript.DestroyCount = 0;
        DispatchPacketCountingScript.AwakeCount = 0;
        try
        {
            byte[] packet = BuildLifecycleControls(
                (ScriptDispatchControlKind.Disable, [disableHandle]),
                (ScriptDispatchControlKind.Awake, [laterControlHandle]),
                (ScriptDispatchControlKind.Destroy, [disableHandle]),
                (ScriptDispatchControlKind.Destroy, [fatalDestroyHandle, sameControlHandle]),
                (ScriptDispatchControlKind.Destroy, [laterControlHandle]));

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
            string detail = new UTF8Encoding(false, true).GetString(
                packet,
                checked((int)response.PayloadOffset),
                checked((int)response.PayloadLength));

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, returned);
            Assert.Equal(ScriptPacketStatus.FatalManaged, response.Status);
            Assert.Contains("first fatal disable", detail);
            Assert.DoesNotContain("later fatal destroy", detail);
            Assert.Equal(1, DispatchPacketFatalDestroyScript.DestroyCount);
            Assert.Equal(0, DispatchPacketCountingScript.AwakeCount);
            Assert.All(handles, handle => Assert.Null(MarshalHelper.GetBehaviour(handle)));
        }
        finally
        {
            AcaciaScript.Current = null;
            foreach (ulong handle in handles)
            {
                if (MarshalHelper.GetBehaviour(handle) is not null)
                    MarshalHelper.Free(handle);
            }
        }
    }

    [Fact]
    public unsafe void ControlPacketRejectsPayloadThatSkipsPartOfNestedTail()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                HandleBits(handle),
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset + 8,
                ScriptPacketWire.DispatchLifecycleEntrySize - 8);

            AssertInvalidPacket(packet);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void ControlPacketRejectsGapBeforeNestedEntries()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            const int entryOffset = CanonicalEntryOffset + 8;
            byte[] packet = BuildLifecycleControl(
                HandleBits(handle),
                entryOffset,
                entryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                entryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);

            AssertInvalidPacket(packet);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void ControlPacketRejectsTrailingBytesAfterNestedTail()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            int usedBytes = CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize + 8;
            byte[] packet = BuildLifecycleControl(
                HandleBits(handle),
                CanonicalEntryOffset,
                usedBytes,
                CanonicalEntryOffset,
                usedBytes - CanonicalEntryOffset);

            AssertInvalidPacket(packet);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void PhysicsControlsAcceptCanonicalMultiEntryCollisionAndTriggerTails()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(handle);

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public unsafe void PhysicsControlsObserveStorageEpochBeforeDispatchCompletes()
    {
        ScriptOwnerCache.EvictAll();
        ulong handle = MarshalHelper.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(handle);
            BinaryPrimitives.WriteUInt64LittleEndian(packet.AsSpan(56), 17);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            FieldInfo epochField = typeof(ScriptOwnerCache).GetField(
                "s_storageEpoch",
                BindingFlags.NonPublic | BindingFlags.Static)!;
            Assert.Equal(17UL, Assert.IsType<ulong>(epochField.GetValue(null)));
        }
        finally
        {
            MarshalHelper.Free(handle);
            ScriptOwnerCache.EvictAll();
        }
    }

    [Fact]
    public unsafe void CollisionControlRejectsNonCanonicalContactGap()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(HandleBits(handle));
            BinaryPrimitives.WriteUInt32LittleEndian(packet.AsSpan(240 + 24), 296);

            AssertInvalidPacket(packet);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void Collision3DRejectsNegativeZeroImpulse1Lane()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(HandleBits(handle));
            BinaryPrimitives.WriteUInt32LittleEndian(packet.AsSpan(240 + 36), 0x8000_0000);

            AssertInvalidPacket(packet);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public void ControlPacketRejectsTooManyTopLevelControls()
    {
        int usedBytes = checked(
            ScriptPacketWire.HeaderSize +
            (ScriptPacketWire.MaxPhaseEntries + 1) * ScriptPacketWire.DispatchControlSize);
        var packet = new byte[usedBytes];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)usedBytes),
                0,
                ScriptPacketWire.MaxPhaseEntries + 1U,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                12,
                0,
                7));

        AssertInvalidPacket(packet);
    }
}
