using System.Buffers.Binary;
using System.Reflection;
using System.Text;
using Acacia.Engine;
using Xunit;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketFatalScript : AcaciaScript, IAwake
{
    public void Awake() => throw EngineAccessException.OffThread(GetType(), 1, 1);
}

internal sealed partial class DispatchPacketOrdinaryScript : AcaciaScript, IAwake
{
    public void Awake() => throw new InvalidOperationException("contained user failure");
}

internal sealed partial class DispatchPacketThrowingDestroyScript : AcaciaScript, IOnDestroy
{
    public void OnDestroy() => throw new InvalidOperationException("contained destroy failure");
}

internal sealed partial class DispatchPacketFatalDisableScript : AcaciaScript, IOnDisable
{
    public void OnDisable() => throw new ScriptDispatchFatalException("first fatal disable");
}

internal sealed partial class DispatchPacketFatalDestroyScript : AcaciaScript, IOnDestroy
{
    internal static int DestroyCount;

    public void OnDestroy()
    {
        DestroyCount++;
        throw new ScriptDispatchFatalException("later fatal destroy");
    }
}

internal sealed partial class DispatchPacketCountingScript : AcaciaScript, IAwake
{
    internal static int AwakeCount;

    public void Awake() => AwakeCount++;
}

internal sealed partial class DispatchPacketNoopAwakeScript : AcaciaScript, IAwake
{
    public void Awake()
    {
    }
}

internal sealed partial class DispatchPacketUpdateStressScript : AcaciaScript, IUpdate
{
    internal static int UpdateCount;

    public void Update() => UpdateCount++;
}

internal sealed partial class DispatchPacketStartUpdateOrderScript : AcaciaScript, IStart, IUpdate
{
    internal static readonly List<string> Calls = new();

    internal string Name { get; set; } = string.Empty;

    public void Start() => Calls.Add($"{Name}.Start");

    public void Update() => Calls.Add($"{Name}.Update");
}

internal sealed partial class DispatchPacketAttachmentOnlyScript : AcaciaScript
{
    protected override ulong WovenScriptLayoutId => 0xda01;
}

internal sealed partial class DispatchPacketAttachmentLifecycleScript : AcaciaScript,
    IAwake,
    IOnEnable
{
    internal static ScriptOwnerKey? AwakeOwner;
    internal static ScriptOwnerKey? EnableOwner;

    protected override ulong WovenScriptLayoutId => 0xda02;

    public void Awake() => AwakeOwner = PacketOwnerKey;

    public void OnEnable() => EnableOwner = PacketOwnerKey;
}

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class ScriptDispatchPacketTests : IDisposable
{
    private const int Capacity = ScriptPacketWire.HeaderSize + ScriptPacketWire.MaxUtf8Bytes;
    private const int CanonicalEntryOffset =
        ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize;
    private const ulong AttachmentEntityBits = 0x0000000100000001;

    public ScriptDispatchPacketTests()
    {
        ScriptOwnerCache.EvictAll();
        ScriptDispatchPacket.OverlayBeginForTests = static () => { };
        ScriptDispatchPacket.OverlayEndForTests = static () => { };
    }

    public void Dispose()
    {
        ScriptDispatchPacket.OverlayBeginForTests = null;
        ScriptDispatchPacket.OverlayEndForTests = null;
        ScriptOwnerCache.EvictAll();
    }

    [Fact]
    public void AttachmentControlBindsCallbackFreeScriptOwner()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        script.SetManagedEnabled(false);
        ulong typeId = RegisterManagedType(script);
        const ulong attachmentIdentity = 0xa11;
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
            byte[] packet = BuildAttachmentControls(
                handle,
                typeId,
                attachmentIdentity,
                includeLifecycle: false);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            Assert.True(script.Enabled);
            Assert.Equal(
                ScriptOwnerKey.ForScript(
                    AttachmentEntityBits,
                    typeId,
                    script.ScriptLayoutId,
                    attachmentIdentity),
                script.PacketOwnerKey);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlSynchronizesDisabledStateWithoutLifecycleCallback()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        ulong typeId = RegisterManagedType(script);
        const ulong attachmentIdentity = 0xa15;
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            Assert.True(script.Enabled);
            byte[] packet = BuildAttachmentControls(
                handle,
                typeId,
                attachmentIdentity,
                includeLifecycle: false,
                enabled: false);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            Assert.False(script.Enabled);
            Assert.Equal(
                ScriptOwnerKey.ForScript(
                    AttachmentEntityBits,
                    typeId,
                    script.ScriptLayoutId,
                    attachmentIdentity),
                script.PacketOwnerKey);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlPrecedesAwakeAndEnable()
    {
        DispatchPacketAttachmentLifecycleScript.AwakeOwner = null;
        DispatchPacketAttachmentLifecycleScript.EnableOwner = null;
        var script = new DispatchPacketAttachmentLifecycleScript();
        ulong typeId = RegisterManagedType(script);
        const ulong attachmentIdentity = 0xa12;
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(
                handle,
                typeId,
                attachmentIdentity,
                includeLifecycle: true);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            ScriptOwnerKey expected = ScriptOwnerKey.ForScript(
                AttachmentEntityBits,
                typeId,
                script.ScriptLayoutId,
                attachmentIdentity);
            Assert.Equal(expected, DispatchPacketAttachmentLifecycleScript.AwakeOwner);
            Assert.Equal(expected, DispatchPacketAttachmentLifecycleScript.EnableOwner);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlRejectsManagedTypeMismatchAsFatal()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(
                handle,
                checked(typeId + 1),
                0xa13,
                includeLifecycle: false);

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, Invoke(packet));
            Assert.Equal(
                ScriptPacketStatus.FatalManaged,
                ScriptPacketWire.ReadHeader(packet).Status);
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Fact]
    public void AttachmentControlRejectsZeroIdentityBeforeBinding()
    {
        var script = new DispatchPacketAttachmentOnlyScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildAttachmentControls(
                handle,
                typeId,
                0xa14,
                includeLifecycle: false);
            BinaryPrimitives.WriteUInt64LittleEndian(
                packet.AsSpan(CanonicalEntryOffset + 24),
                0);

            Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(packet));
            Assert.Throws<InvalidOperationException>(() => script.PacketOwnerKey);
        }
        finally
        {
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public unsafe void HeaderOnlyCapacityIsRejectedWithoutClaimingAResponsePacket()
    {
        var packet = new byte[ScriptPacketWire.HeaderSize];
        packet.AsSpan().Fill(0x5a);

        uint returned = Invoke(packet);

        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, returned);
        Assert.All(packet, value => Assert.Equal((byte)0x5a, value));
    }

    [Fact]
    public unsafe void MinimumResponseCapacityWritesCanonicalNonemptyErrorDetail()
    {
        var packet = new byte[ScriptPacketWire.HeaderSize + 1];

        Assert.Equal((uint)ScriptPacketStatus.InvalidPacket, Invoke(packet));

        ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);
        Assert.Equal(ScriptPacketStatus.InvalidPacket, response.Status);
        Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.PayloadOffset);
        Assert.Equal(1U, response.PayloadLength);
        Assert.Equal((uint)packet.Length, response.UsedBytes);
        Assert.Equal(response.UsedBytes, response.RequiredBytes);
    }

    [Fact]
    public unsafe void ControlPacketAcceptsExactWholeNestedTail()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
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

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
            Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.UsedBytes);
            Assert.Equal(0U, response.PayloadOffset);
            Assert.Equal(0U, response.PayloadLength);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void LifecycleControlTreatsWrongTypeHandleAsFatalManaged()
    {
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new object());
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

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, returned);
            Assert.Equal(ScriptPacketStatus.FatalManaged, response.Status);
            Assert.Equal(
                ScriptPacketFlags.Response | ScriptPacketFlags.Fatal,
                response.Flags);
            Assert.NotEqual(0U, response.PayloadLength);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public void EngineAccessExceptionReturnsFatalManagedResponse()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketFatalScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                handle,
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

            Assert.Equal((uint)ScriptPacketStatus.FatalManaged, returned);
            Assert.Equal(ScriptPacketStatus.FatalManaged, response.Status);
            Assert.Equal(
                ScriptPacketFlags.Response | ScriptPacketFlags.Fatal,
                response.Flags);
            Assert.Contains("script thread", detail);
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
    }

    [Fact]
    public void OrdinaryUserExceptionIsContainedAsOk()
    {
        ulong handle = MarshalHelper.Alloc(new DispatchPacketOrdinaryScript());
        try
        {
            byte[] packet = BuildLifecycleControl(
                handle,
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
            Assert.Equal((uint)ScriptPacketWire.HeaderSize, response.UsedBytes);
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
    }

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
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(HandleBits(handle));

            uint returned = Invoke(packet);
            ScriptPacketHeader response = ScriptPacketWire.ReadHeader(packet);

            Assert.Equal((uint)ScriptPacketStatus.Ok, returned);
            Assert.Equal(ScriptPacketStatus.Ok, response.Status);
            Assert.Equal(ScriptPacketFlags.Response, response.Flags);
        }
        finally
        {
            handle.Free();
        }
    }

    [Fact]
    public unsafe void PhysicsControlsObserveStorageEpochBeforeDispatchCompletes()
    {
        ScriptOwnerCache.EvictAll();
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] packet = BuildPhysicsControls(HandleBits(handle));
            BinaryPrimitives.WriteUInt64LittleEndian(packet.AsSpan(56), 17);

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));

            FieldInfo epochField = typeof(ScriptOwnerCache).GetField(
                "s_storageEpoch",
                BindingFlags.NonPublic | BindingFlags.Static)!;
            Assert.Equal(17UL, Assert.IsType<ulong>(epochField.GetValue(null)));
        }
        finally
        {
            handle.Free();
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
            (ushort)ScriptDispatchControlKind.Trigger3D);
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
                    184,
                    0,
                    2,
                    ScriptPacketWire.HeaderSize,
                    128,
                    56,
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
                    ScriptDispatchControlKind.Trigger3D,
                    152,
                    1,
                    1,
                    0));
            ScriptPacketWire.WriteDispatchLifecycleEntry(
                packet.AsSpan(128),
                new ScriptDispatchLifecycleEntry(handle, 1, 1));
            ScriptPacketWire.WriteDispatchTriggerEntry(
                packet.AsSpan(152),
                new ScriptDispatchTriggerEntry(handle, 1, 2, 0));
            packet[177] = 1;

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
        RuntimeGCHandle handle = RuntimeGCHandle.Alloc(new DispatchPacketNoopAwakeScript());
        try
        {
            byte[] malformed = BuildLifecycleControl(
                HandleBits(handle),
                CanonicalEntryOffset,
                CanonicalEntryOffset + ScriptPacketWire.DispatchLifecycleEntrySize,
                CanonicalEntryOffset,
                ScriptPacketWire.DispatchLifecycleEntrySize);
            BinaryPrimitives.WriteUInt64LittleEndian(malformed.AsSpan(56), 99);
            malformed[ScriptPacketWire.HeaderSize + 2] = 1;

            AssertInvalidPacket(malformed);

            byte[] valid = BuildLifecycleControl(
                HandleBits(handle),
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
            handle.Free();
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

    private static byte[] BuildPhysicsControls(ulong gcHandle)
    {
        const int usedBytes = 592;
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(
            packet,
            new ScriptPacketHeader(
                ScriptPacketOpcode.DispatchControl,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                usedBytes,
                0,
                4,
                ScriptPacketWire.HeaderSize,
                192,
                usedBytes - 192,
                14,
                0,
                7));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(64),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Collision3D,
                192,
                2,
                1,
                0));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(96),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Collision2D,
                352,
                2,
                1,
                0));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(128),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Trigger3D,
                496,
                2,
                1,
                0));
        ScriptPacketWire.WriteDispatchControl(
            packet.AsSpan(160),
            new ScriptDispatchControlRecord(
                ScriptDispatchControlKind.Trigger2D,
                560,
                1,
                1,
                0));

        ScriptPacketWire.WriteDispatchCollisionEntry(
            packet.AsSpan(192),
            new ScriptDispatchCollisionEntry(gcHandle, 1, 2, 0, 0, 3.0f, 0.0f, 0));
        ScriptPacketWire.WriteDispatchCollisionEntry(
            packet.AsSpan(240),
            new ScriptDispatchCollisionEntry(gcHandle, 1, 2, 288, 2, 4.0f, 0.0f, 2));
        ScriptPacketWire.WriteDispatchContactPoint3D(
            packet.AsSpan(288),
            new ScriptDispatchContactPoint3D(1, 2, 3, 4, 5, 6, 7, 8));
        ScriptPacketWire.WriteDispatchContactPoint3D(
            packet.AsSpan(320),
            new ScriptDispatchContactPoint3D(9, 10, 11, 12, 13, 14, 15, 16));

        ScriptPacketWire.WriteDispatchCollisionEntry(
            packet.AsSpan(352),
            new ScriptDispatchCollisionEntry(gcHandle, 1, 2, 448, 1, 5.0f, 6.0f, 1));
        ScriptPacketWire.WriteDispatchCollisionEntry(
            packet.AsSpan(400),
            new ScriptDispatchCollisionEntry(gcHandle, 1, 2, 472, 1, 7.0f, 8.0f, 2));
        ScriptPacketWire.WriteDispatchContactPoint2D(
            packet.AsSpan(448),
            new ScriptDispatchContactPoint2D(1, 2, 3, 4, 5, 6));
        ScriptPacketWire.WriteDispatchContactPoint2D(
            packet.AsSpan(472),
            new ScriptDispatchContactPoint2D(7, 8, 9, 10, 11, 12));

        ScriptPacketWire.WriteDispatchTriggerEntry(
            packet.AsSpan(496),
            new ScriptDispatchTriggerEntry(gcHandle, 1, 2, 0));
        ScriptPacketWire.WriteDispatchTriggerEntry(
            packet.AsSpan(528),
            new ScriptDispatchTriggerEntry(gcHandle, 1, 2, 2));
        ScriptPacketWire.WriteDispatchTriggerEntry(
            packet.AsSpan(560),
            new ScriptDispatchTriggerEntry(gcHandle, 1, 2, 1));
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
