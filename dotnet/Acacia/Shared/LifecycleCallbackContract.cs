#if !NET6_0_OR_GREATER
using System;
using System.Collections.Generic;
#endif

namespace Acacia.Shared
{
    internal static class LifecycleCallbackContract
    {
        internal const string EngineInterfacePrefix = "Acacia.Engine.";
        internal const string HandleInterfaceSimpleName = "IHandle";
        internal const string RequiredScriptBaseName = "AcaciaScript";

        internal static IReadOnlyList<LifecycleCallback> Callbacks { get; } =
            Array.AsReadOnly(
                new LifecycleCallback[]
                {
                    new LifecycleCallback("IAwake", "Awake", 1 << 0, false),
                    new LifecycleCallback("IStart", "Start", 1 << 1, false),
                    new LifecycleCallback("IUpdate", "Update", 1 << 2, false),
                    new LifecycleCallback("IFixedUpdate", "FixedUpdate", 1 << 3, false),
                    new LifecycleCallback("ILateUpdate", "LateUpdate", 1 << 4, false),
                    new LifecycleCallback("IOnEnable", "OnEnable", 1 << 5, false),
                    new LifecycleCallback("IOnDisable", "OnDisable", 1 << 6, true),
                    new LifecycleCallback("IOnDestroy", "OnDestroy", 1 << 7, true),
                    new LifecycleCallback("IOnApplicationQuit", "OnApplicationQuit", 1 << 8, true),
                    new LifecycleCallback("IOnApplicationFocusGained", "OnApplicationFocusGained", 1 << 9, true),
                    new LifecycleCallback("IOnApplicationFocusLost", "OnApplicationFocusLost", 1 << 10, true),
                    new LifecycleCallback("IOnApplicationSuspended", "OnApplicationSuspended", 1 << 11, true),
                    new LifecycleCallback("IOnApplicationResumed", "OnApplicationResumed", 1 << 12, true),
                    new LifecycleCallback("IOnLowMemory", "OnLowMemory", 1 << 13, true),
                }
            );

        internal static bool TryGetCallbackBit(string simpleInterfaceName, out ushort bit)
        {
            for (int i = 0; i < Callbacks.Count; i++)
            {
                LifecycleCallback callback = Callbacks[i];
                if (string.Equals(callback.InterfaceSimpleName, simpleInterfaceName, StringComparison.Ordinal))
                {
                    bit = callback.CallbackBit;
                    return true;
                }
            }

            bit = 0;
            return false;
        }

        internal static string? RequiredBaseForInterface(string simpleInterfaceName)
        {
            if (
                string.Equals(simpleInterfaceName, HandleInterfaceSimpleName, StringComparison.Ordinal)
                || TryGetCallbackBit(simpleInterfaceName, out _)
            )
            {
                return RequiredScriptBaseName;
            }

            return null;
        }
    }
}
