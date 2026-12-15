using System.Collections.Generic;

namespace Acacia.Shared
{
    internal readonly struct LifecycleCallback
    {
        internal LifecycleCallback(
            string interfaceSimpleName,
            string methodName,
            ushort callbackBit,
            bool requiresExclusiveRuntime
        )
        {
            InterfaceSimpleName = interfaceSimpleName;
            InterfaceFullName = LifecycleCallbackContract.EngineInterfacePrefix + interfaceSimpleName;
            MethodName = methodName;
            CallbackBit = callbackBit;
            RequiresExclusiveRuntime = requiresExclusiveRuntime;
        }

        internal string InterfaceSimpleName { get; }
        internal string InterfaceFullName { get; }
        internal string MethodName { get; }
        internal ushort CallbackBit { get; }
        internal bool RequiresExclusiveRuntime { get; }
    }
}
