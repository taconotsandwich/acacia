namespace Acacia.Engine.Timeline;

/// <summary>
/// The Rust script method tables <see cref="MethodCallBinder"/> falls back to, reached through
/// two native calls. Tests replace the delegates and call <see cref="Reset"/> when done.
/// </summary>
internal static class NativeScriptMethods
{
    internal static Func<string, string, NativeMethodTarget> Lookup = LookupNative;

    internal static Func<Entity, ulong, string, StatusCode> Invoke = InvokeNative;

    internal static void Reset()
    {
        Lookup = LookupNative;
        Invoke = InvokeNative;
    }

    private static NativeMethodTarget LookupNative(string typeName, string method)
    {
        byte[] type = RuntimeReferenceGuards.StrictUtf8.GetBytes(typeName);
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(method);
        uint match = 0;
        ulong scriptType = 0;
        byte hasMethod = 0;
        unsafe
        {
            fixed (byte* typePtr = type)
            fixed (byte* namePtr = name)
            {
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_native_script_method_lookup(
                        (nint)typePtr,
                        type.Length,
                        (nint)namePtr,
                        name.Length,
                        (nint)(&match),
                        (nint)(&scriptType),
                        (nint)(&hasMethod)
                    ),
                    "Rust script method lookup failed"
                );
            }
        }
        return new NativeMethodTarget((ScriptMethodMatch)match, scriptType, hasMethod != 0);
    }

    private static StatusCode InvokeNative(Entity entity, ulong scriptType, string method)
    {
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(method);
        unsafe
        {
            fixed (byte* namePtr = name)
            {
                return NativeMethods.acacia_native_script_invoke_method(
                    entity,
                    new ScriptTypeId { Id = scriptType },
                    (nint)namePtr,
                    name.Length
                );
            }
        }
    }
}
