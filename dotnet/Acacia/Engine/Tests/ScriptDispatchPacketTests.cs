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

internal sealed partial class DispatchPacketApplicationSignalScript : AcaciaScript,
    IOnApplicationQuit,
    IOnApplicationFocusGained,
    IOnApplicationFocusLost
{
    internal static readonly List<string> Calls = new();

    public void OnApplicationQuit() => Calls.Add("quit");

    public void OnApplicationFocusGained() => Calls.Add("gained");

    public void OnApplicationFocusLost() => Calls.Add("lost");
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
public sealed partial class ScriptDispatchPacketTests : IDisposable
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
    public void ApplicationSignalControlsReachTheirOwnCallback()
    {
        DispatchPacketApplicationSignalScript.Calls.Clear();
        ulong handle = MarshalHelper.Alloc(new DispatchPacketApplicationSignalScript());
        try
        {
            // One control per signal, exactly as the host emits them: the three
            // are separate callbacks, never one call carrying a flag.
            byte[] packet = BuildLifecycleControls(
                (ScriptDispatchControlKind.ApplicationFocusGained, [handle]),
                (ScriptDispatchControlKind.ApplicationFocusLost, [handle]),
                (ScriptDispatchControlKind.ApplicationQuit, [handle]));

            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(packet));
            Assert.Equal(
                new[] { "gained", "lost", "quit" },
                DispatchPacketApplicationSignalScript.Calls);
        }
        finally
        {
            AcaciaScript.Current = null;
            MarshalHelper.Free(handle);
        }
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
        ulong handle = MarshalHelper.Alloc(new DispatchPacketNoopAwakeScript());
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
            Assert.Equal(0U, response.PayloadOffset);
            Assert.Equal(0U, response.PayloadLength);
        }
        finally
        {
            MarshalHelper.Free(handle);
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
}
