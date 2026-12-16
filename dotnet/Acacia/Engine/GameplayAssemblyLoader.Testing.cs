#if ACACIA_EDITOR
using System.Reflection;

namespace Acacia.Engine;

internal static partial class GameplayAssemblyLoader
{
    internal static int DispatchTests(nint requestPtr, int requestLen, nint responsePtr, int responseCapacity)
    {
        Assembly assembly = _loadedAssembly
            ?? throw new InvalidOperationException("No gameplay assembly is loaded for project tests.");
        Type bootstrap = assembly.GetType("Acacia.Testing.GeneratedTestBootstrap", throwOnError: true)!;
        MethodInfo method = bootstrap.GetMethod("DispatchManaged", BindingFlags.Public | BindingFlags.Static)
            ?? throw new InvalidOperationException(
                "The loaded gameplay assembly was not built with project test entry points."
            );
        // Resolve against this collectible project assembly only. Keeping the
        // delegate local also avoids rooting its ALC after gameplay shutdown.
        var dispatch = method.CreateDelegate<Func<nint, int, nint, int, int>>();
        return dispatch(requestPtr, requestLen, responsePtr, responseCapacity);
    }
}
#endif
