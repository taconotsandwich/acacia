using System.Buffers.Binary;
using Xunit;

namespace Acacia.Engine.Tests;

internal sealed partial class DispatchPacketMethodScript : AcaciaScript, IGeneratedScriptMethods
{
    protected override ulong WovenScriptLayoutId => 0xda03;
    internal int Calls;
    internal bool Throw;
    internal byte[] Arguments = [];

    public void InvokeScriptMethod(ulong methodId, ReadOnlySpan<byte> arguments)
    {
        Assert.Same(this, Current);
        Assert.Equal(ulong.MaxValue, methodId);
        Calls++;
        Arguments = arguments.ToArray();
        if (Throw)
            throw new InvalidOperationException("contained method failure");
    }
}

public sealed partial class ScriptDispatchPacketTests
{
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void MethodDispatchUsesTheBoundScriptCallbackScope(bool throws)
    {
        var script = new DispatchPacketMethodScript { Throw = throws };
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            Assert.Equal((uint)ScriptPacketStatus.Ok,
                Invoke(BuildAttachmentControls(handle, typeId, 11, false)));
            Assert.Equal((uint)ScriptPacketStatus.Ok, Invoke(BuildMethod(handle, typeId, 11)));
            Assert.Equal(1, script.Calls);
            Assert.Equal(new byte[] { 1, 2, 3 }, script.Arguments);
            Assert.Null(AcaciaScript.Current);
        }
        finally
        {
            ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits);
        }
    }

    [Theory]
    [InlineData(0)]
    [InlineData(1)]
    [InlineData(2)]
    public void MethodArgumentsAreValidatedBeforeCallbacks(int corruption)
    {
        var script = new DispatchPacketMethodScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            byte[] packet = BuildMethod(handle, typeId, 11);
            switch (corruption)
            {
                case 0: BinaryPrimitives.WriteUInt32LittleEndian(packet.AsSpan(136), 136); break;
                case 1: BinaryPrimitives.WriteUInt32LittleEndian(packet.AsSpan(140), uint.MaxValue); break;
                case 2: packet[147] = 1; break;
            }
            AssertInvalidPacket(packet);
            Assert.Equal(0, script.Calls);
        }
        finally { MarshalHelper.Free(handle); }
    }

    [Fact]
    public void MethodDispatchRejectsAReplacedAttachment()
    {
        var script = new DispatchPacketMethodScript();
        ulong typeId = RegisterManagedType(script);
        ulong handle = MarshalHelper.Alloc(script);
        try
        {
            Assert.Equal((uint)ScriptPacketStatus.Ok,
                Invoke(BuildAttachmentControls(handle, typeId, 12, false)));
            Assert.Equal((uint)ScriptPacketStatus.FatalManaged,
                Invoke(BuildMethod(handle, typeId, 11)));
            Assert.Equal(0, script.Calls);
        }
        finally { ScriptBridge.InvokeDestroy(handle, AttachmentEntityBits); }
    }

    private static byte[] BuildMethod(ulong handle, ulong typeId, ulong attachment)
    {
        var packet = new byte[Capacity];
        ScriptPacketWire.WriteHeader(packet, new ScriptPacketHeader(
            ScriptPacketOpcode.DispatchControl, ScriptPacketFlags.None, ScriptPacketStatus.Ok,
            152, 0, 1, 64, 96, 56, 21, 0, 7));
        ScriptPacketWire.WriteDispatchControl(packet.AsSpan(64), new ScriptDispatchControlRecord(
            ScriptDispatchControlKind.InvokeMethod, 96, 1, 1, 0));
        ScriptPacketWire.WriteDispatchMethodEntry(packet.AsSpan(96), new ScriptDispatchMethodEntry(
            handle, AttachmentEntityBits, typeId, attachment, ulong.MaxValue, 144, 3));
        packet[144] = 1;
        packet[145] = 2;
        packet[146] = 3;
        return packet;
    }
}
