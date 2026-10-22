using System.Buffers.Binary;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Networking;

public readonly record struct ScriptRpcMethod(
    ulong Id, ulong Signature, bool IsServerRpc, bool RequireOwner, bool Predict);

public enum RpcPhase : uint { Authority, Prediction, Replay }

public readonly record struct RpcContext(
    ClientId Sender, ulong NetworkEntity, ulong Sequence, uint InputTick, ulong ReceivedFrame, RpcPhase Phase)
{
    public static RpcContext Read(ref ReadOnlySpan<byte> arguments)
    {
        if (arguments.Length < 40 || arguments.Length > 40 + 65536 ||
            BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..]) > (uint)RpcPhase.Replay)
            throw new InvalidOperationException("RPC context is malformed.");
        var context = new RpcContext(
            new ClientId(BinaryPrimitives.ReadUInt64LittleEndian(arguments)),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[8..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[16..]),
            BinaryPrimitives.ReadUInt32LittleEndian(arguments[32..]),
            BinaryPrimitives.ReadUInt64LittleEndian(arguments[24..]),
            (RpcPhase)BinaryPrimitives.ReadUInt32LittleEndian(arguments[36..]));
        if (context.NetworkEntity == 0 || context.Sequence == 0)
            throw new InvalidOperationException("RPC context has an invalid identity.");
        arguments = arguments[40..];
        return context;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiScriptRpcRequest
{
    public ulong Entity;
    public ulong ScriptType;
    public ulong Attachment;
    public ulong Method;
    public ulong Recipient;
    public uint Target;
}

public static partial class Network
{
    /// <summary>
    /// Send a script RPC. The engine stamps it with the number of the current fixed step
    /// (the last step outside one) as its <see cref="RpcContext.InputTick"/>.
    /// </summary>
    public static unsafe void SendScriptRpc(
        AcaciaScript script, ulong method, RpcTarget? target,
        ClientId recipient, ReadOnlySpan<byte> payload)
    {
        ArgumentNullException.ThrowIfNull(script);
        if (payload.Length > 65536)
            throw new ArgumentOutOfRangeException(nameof(payload));
        if (script.Entity.Inner.Bits == 0 || script.AttachmentIdentity == 0)
            throw new InvalidOperationException("RPC requires a live script attachment.");
        if (target is < RpcTarget.All or > RpcTarget.Observers ||
            (target != RpcTarget.Single && recipient != ClientId.None))
            throw new ArgumentException("RPC recipient is only valid for a single-peer target.");
        FfiScriptRpcRequest request = new()
        {
            Entity = script.Entity.Inner.Bits,
            ScriptType = script.ScriptTypeId,
            Attachment = script.AttachmentIdentity,
            Method = method,
            Recipient = recipient.Raw,
            Target = target.HasValue ? (uint)target.Value : 255,
        };
        fixed (byte* bytes = payload)
        {
            NetStatus.ThrowIfError(NativeMethods.acacia_net_script_rpc_send(
                (IntPtr)(&request), (IntPtr)bytes, payload.Length), "Send script RPC");
        }
    }
}
