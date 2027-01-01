using System.Buffers.Binary;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    internal static byte[] RpcArguments(byte[] payload)
    {
        byte[] bytes = new byte[40 + payload.Length];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, ulong.MaxValue);
        BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(8), ulong.MaxValue - 1);
        BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(16), ulong.MaxValue - 2);
        BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(24), ulong.MaxValue - 3);
        BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(32), uint.MaxValue);
        payload.CopyTo(bytes, 40);
        return bytes;
    }

    [Fact]
    public void GeneratedRpcInvokesPrivateMethodWithTrustedContextAndBoundedArguments()
    {
        var writer = new PostcardWriter(64);
        writer.WriteU64(ulong.MaxValue);
        writer.WriteSeqLen(2);
        writer.WriteU8(8);
        writer.WriteU8(9);
        writer.WriteSeqLen(2);
        writer.WriteI32(-1);
        writer.WriteI32(int.MaxValue);
        Assert.Equal(
            new byte[] { 255, 255, 255, 255, 255, 255, 255, 255, 255, 1, 2, 8, 9, 2, 1, 254, 255, 255, 255, 15 },
            writer.ToArray()
        );
        var script = new RpcGameplayFixture { Entity = new Entity(7) };
        ((IGeneratedScriptMethods)script).InvokeScriptMethod(
            XxHash3.HashUtf8("Game.Player::Apply"),
            RpcArguments(writer.ToArray())
        );
        Assert.Equal(1, script.Calls);
        Assert.Equal(ulong.MaxValue, script.Number);
        Assert.Equal(new byte[] { 8, 9 }, script.Values);
        Assert.Equal(new[] { -1, int.MaxValue }, script.Deltas);
        Assert.Equal(
            new RpcContext(
                new ConnectionId(ulong.MaxValue),
                new Entity(7),
                ulong.MaxValue - 1,
                ulong.MaxValue - 2,
                uint.MaxValue,
                ulong.MaxValue - 3,
                RpcPhase.Authority
            ),
            script.LastContext
        );
    }

    [Theory]
    [InlineData(RpcPhase.Prediction)]
    [InlineData(RpcPhase.Replay)]
    public void GeneratedRpcReceivesTheHostPredictionPhase(RpcPhase phase)
    {
        byte[] bytes = RpcArguments([1, 0, 0]);
        BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(36), (uint)phase);
        var script = new RpcGameplayFixture();
        ((IGeneratedScriptMethods)script).InvokeScriptMethod(XxHash3.HashUtf8("Game.Player::Apply"), bytes);
        Assert.Equal(phase, script.LastContext.Phase);
        Assert.Equal(1, script.Calls);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void GeneratedRpcRejectsOversizedCollectionsBeforeCallingGameplay(bool list)
    {
        var writer = new PostcardWriter(32);
        writer.WriteU64(1);
        if (list)
            writer.WriteSeqLen(0);
        writer.WriteSeqLen(int.MaxValue);
        byte[] bytes = RpcArguments(writer.ToArray());
        var script = new RpcGameplayFixture();
        Assert.Throws<InvalidOperationException>(() =>
            ((IGeneratedScriptMethods)script).InvokeScriptMethod(XxHash3.HashUtf8("Game.Player::Apply"), bytes)
        );
        Assert.Equal(0, script.Calls);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void GeneratedRpcRejectsTrailingArgumentsAndMalformedContext(bool malformedContext)
    {
        byte[] bytes = RpcArguments(malformedContext ? [1, 0, 0] : [1, 0, 0, 99]);
        if (malformedContext)
            bytes[36] = 3;
        var script = new RpcGameplayFixture();
        Assert.Throws<InvalidOperationException>(() =>
            ((IGeneratedScriptMethods)script).InvokeScriptMethod(XxHash3.HashUtf8("Game.Player::Apply"), bytes)
        );
        Assert.Equal(0, script.Calls);
    }

    [Fact]
    public void GeneratedRpcSendRejectsArgumentsAboveThePayloadLimit()
    {
        // The number, the length prefix of the bytes and the empty list take five bytes of the 65536.
        var script = new RpcGameplayFixture();
        Assert.Throws<InvalidOperationException>(() => script.SendApply(1, new byte[65536 - 5], []));
        Assert.Throws<ArgumentOutOfRangeException>(() => script.SendApply(1, new byte[65536 - 4], []));
    }
}
