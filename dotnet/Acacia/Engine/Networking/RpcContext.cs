using System.Buffers.Binary;

namespace Acacia.Engine.Networking;

public readonly record struct RpcContext(
    ConnectionId Sender,
    ulong NetworkEntity,
    ulong Sequence,
    uint InputTick,
    ulong ReceivedFrame,
    RpcPhase Phase
)
{
    public static RpcContext Read(ref ReadOnlySpan<byte> arguments)
    {
        if (
            arguments.Length < 40
            || arguments.Length > 40 + 65536
            || BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..]) > (uint)RpcPhase.Replay
        )
            throw new InvalidOperationException("RPC context is malformed.");
        var context = new RpcContext(
            new ConnectionId(BinaryPrimitives.ReadUInt64LittleEndian(arguments)),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(arguments[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[24..]),
            (RpcPhase)BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..])
        );
        if (context.NetworkEntity == 0 || context.Sequence == 0)
            throw new InvalidOperationException("RPC context has an invalid identity.");
        arguments = arguments[40..];
        return context;
    }
}
