using System.Buffers.Binary;
using System.ComponentModel;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>Reads the context the engine puts before the arguments of a script RPC. Generated code calls it.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ScriptRpcContext
{
    private const int Size = 40;
    private const int MaxPayloadSize = 65536;

    /// <summary>
    /// The context of an RPC that <paramref name="script"/> runs, which is taken off the front of
    /// <paramref name="arguments"/>.
    /// </summary>
    public static RpcContext Read(ref ReadOnlySpan<byte> arguments, AcaciaScript script)
    {
        ArgumentNullException.ThrowIfNull(script);
        if (
            arguments.Length is < Size or > Size + MaxPayloadSize
            || BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..]) > (uint)RpcPhase.Replay
        )
            throw new InvalidOperationException("RPC context is malformed.");
        var context = new RpcContext(
            new ConnectionId(BinaryPrimitives.ReadUInt64LittleEndian(arguments)),
            script.Entity,
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(arguments[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[24..]),
            (RpcPhase)BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..])
        );
        if (context.NetworkEntity == 0 || context.Sequence == 0)
            throw new InvalidOperationException("RPC context has an invalid identity.");
        arguments = arguments[Size..];
        return context;
    }
}
