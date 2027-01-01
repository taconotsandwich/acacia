using System.ComponentModel;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Sends script RPCs. The <c>Send</c> method generated for each <c>[ServerRpc]</c> and <c>[ClientRpc]</c> calls it
/// with the arguments it has encoded.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ScriptRpcSender
{
    /// <summary>
    /// Sends one RPC of <paramref name="script"/>. A null <paramref name="target"/> sends a <c>[ServerRpc]</c>.
    /// The engine stamps the RPC with the number of the current fixed step (the last step outside one) as its
    /// <see cref="RpcContext.InputTick"/>.
    /// </summary>
    public static unsafe void Send(
        AcaciaScript script,
        ulong method,
        RpcTarget? target,
        ConnectionId recipient,
        ReadOnlySpan<byte> payload
    )
    {
        ArgumentNullException.ThrowIfNull(script);
        if (payload.Length > 65536)
            throw new ArgumentOutOfRangeException(nameof(payload));
        if (script.Entity.Bits == 0 || script.AttachmentIdentity == 0)
            throw new InvalidOperationException("RPC requires a live script attachment.");
        if (
            target is < RpcTarget.All or > RpcTarget.Observers
            || (target != RpcTarget.Single && recipient != ConnectionId.None)
        )
            throw new ArgumentException("RPC recipient is only valid for a single-peer target.");
        FfiScriptRpcRequest request = new()
        {
            Entity = script.Entity.Bits,
            ScriptType = script.ScriptTypeId,
            Attachment = script.AttachmentIdentity,
            Method = method,
            Recipient = recipient.Raw,
            Target = target.HasValue ? (uint)target.Value : 255,
        };
        fixed (byte* bytes = payload)
        {
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_script_rpc_send((IntPtr)(&request), (IntPtr)bytes, payload.Length),
                "Send script RPC",
                payload.Length
            );
        }
    }
}
