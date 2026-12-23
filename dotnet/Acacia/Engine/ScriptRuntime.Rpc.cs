using System.Runtime.CompilerServices;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    private sealed class RpcRegistration
    {
        internal ScriptRpcMethod[] Methods { get; set; } = [];
        internal ulong NetworkType { get; set; }
    }

    public static void RegisterNetworkContract<T>(ulong networkType)
        where T : AcaciaScript
    {
        if (networkType == 0)
            throw new ArgumentOutOfRangeException(nameof(networkType));
        lock (RpcMethods)
            RpcMethods.GetValue(typeof(T), static _ => new RpcRegistration()).NetworkType = networkType;
    }

    private static readonly ConditionalWeakTable<Type, RpcRegistration> RpcMethods = new();

    public static void RegisterRpcMethods<T>(ReadOnlySpan<ScriptRpcMethod> methods)
        where T : AcaciaScript, IGeneratedScriptMethods
    {
        if (methods.Length > 4096)
            throw new ArgumentOutOfRangeException(nameof(methods));
        var ids = new HashSet<ulong>();
        foreach (ScriptRpcMethod method in methods)
        {
            if (
                method.Id == 0
                || method.Signature == 0
                || (!method.IsServerRpc && method.RequireOwner)
                || (method.Predict && (!method.IsServerRpc || !method.RequireOwner))
                || !ids.Add(method.Id)
            )
                throw new ArgumentException("Script RPC metadata is invalid.", nameof(methods));
        }
        lock (RpcMethods)
        {
            RpcMethods.GetValue(typeof(T), static _ => new RpcRegistration()).Methods = methods.ToArray();
        }
    }

    private static void RegisterNativeNetworkMetadata(ulong scriptType)
    {
        foreach ((Type managedType, ulong typeId) in TypeIdsByManagedType)
        {
            if (typeId != scriptType || !RpcMethods.TryGetValue(managedType, out RpcRegistration? registration))
                continue;
            if (registration.NetworkType != 0)
            {
                StatusCode status = NativeMethods.acacia_script_register_network_contract(
                    new ScriptTypeId { Id = scriptType },
                    registration.NetworkType
                );
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(
                        NativeErrors.Describe("Failed to register network contract", status)
                    );
            }
            foreach (ScriptRpcMethod method in registration.Methods)
            {
                StatusCode status = NativeMethods.acacia_script_register_rpc(
                    new ScriptTypeId { Id = scriptType },
                    method.Id,
                    method.Signature,
                    method.IsServerRpc ? (byte)0 : (byte)1,
                    method.RequireOwner ? (byte)1 : (byte)0,
                    method.Predict ? (byte)1 : (byte)0
                );
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Failed to register script RPC", status));
            }
        }
    }
}
