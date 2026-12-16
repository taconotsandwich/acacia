namespace Acacia.Engine.Networking;

public static partial class Network
{
    /// <summary>
    /// Send a script RPC. The engine stamps it with the number of the current fixed step
    /// (the last step outside one) as its <see cref="RpcContext.InputTick"/>.
    /// </summary>
    public static unsafe void SendScriptRpc(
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
        if (script.Entity.Inner.Bits == 0 || script.AttachmentIdentity == 0)
            throw new InvalidOperationException("RPC requires a live script attachment.");
        if (
            target is < RpcTarget.All or > RpcTarget.Observers
            || (target != RpcTarget.Single && recipient != ConnectionId.None)
        )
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
            NetStatus.ThrowIfError(
                NativeMethods.acacia_net_script_rpc_send((IntPtr)(&request), (IntPtr)bytes, payload.Length),
                "Send script RPC"
            );
        }
    }
}
