using System.Runtime.CompilerServices;
using Acacia.Engine.Networking;

namespace Acacia.Engine;

public static partial class ScriptRuntime
{
    private sealed class RpcRegistration(ScriptRpcMethod[] methods)
    {
        internal ScriptRpcMethod[] Methods { get; } = methods;
    }

    private static readonly ConditionalWeakTable<Type, RpcRegistration> s_rpcMethods = new();

    public static void RegisterRpcMethods<T>(ReadOnlySpan<ScriptRpcMethod> methods)
        where T : AcaciaScript, IGeneratedScriptMethods
    {
        if (methods.Length > 4096)
            throw new ArgumentOutOfRangeException(nameof(methods));
        var ids = new HashSet<ulong>();
        foreach (ScriptRpcMethod method in methods)
        {
            if (method.Id == 0 || method.Signature == 0 ||
                (!method.IsServerRpc && method.RequireOwner) || !ids.Add(method.Id))
                throw new ArgumentException("Script RPC metadata is invalid.", nameof(methods));
        }
        lock (s_rpcMethods)
        {
            s_rpcMethods.Remove(typeof(T));
            s_rpcMethods.Add(typeof(T), new RpcRegistration(methods.ToArray()));
        }
    }

    private static void RegisterNativeRpcMethods(ulong scriptType)
    {
        foreach ((Type managedType, ulong typeId) in s_typeIdsByManagedType)
        {
            if (typeId != scriptType || !s_rpcMethods.TryGetValue(managedType, out RpcRegistration? registration))
                continue;
            foreach (ScriptRpcMethod method in registration.Methods)
            {
                StatusCode status = NativeMethods.acacia_script_register_rpc(
                    new ScriptTypeId { Id = scriptType }, method.Id, method.Signature,
                    method.IsServerRpc ? (byte)0 : (byte)1, method.RequireOwner ? (byte)1 : (byte)0);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Failed to register script RPC", status));
            }
        }
    }
}
