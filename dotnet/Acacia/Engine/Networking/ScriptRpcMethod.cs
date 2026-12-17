namespace Acacia.Engine.Networking;

[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public readonly record struct ScriptRpcMethod(
    ulong Id,
    ulong Signature,
    bool IsServerRpc,
    bool RequireOwner,
    bool Predict
);
