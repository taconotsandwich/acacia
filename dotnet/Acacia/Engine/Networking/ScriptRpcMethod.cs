namespace Acacia.Engine.Networking;

public readonly record struct ScriptRpcMethod(
    ulong Id,
    ulong Signature,
    bool IsServerRpc,
    bool RequireOwner,
    bool Predict
);
