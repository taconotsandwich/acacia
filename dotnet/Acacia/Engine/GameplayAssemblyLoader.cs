#if ACACIA_EDITOR
using System.Reflection;
using System.Runtime.Loader;

namespace Acacia.Engine;

/// <summary>Manages loading and hot-reloading of the gameplay script assembly via a collectible AssemblyLoadContext.</summary>
internal static class GameplayAssemblyLoader
{
    private static AssemblyLoadContext? _context;
    private static string? _assemblyPath;
    private static Assembly? _loadedAssembly;

    internal static Assembly? LoadedAssembly => _loadedAssembly;

    internal static void Initialize(string assemblyPath)
    {
        _assemblyPath = assemblyPath;
        _context = new AssemblyLoadContext("GameplayScripts", isCollectible: true);
        ScriptRuntime.ClearManagedScriptFactories();
        _loadedAssembly = _context.LoadFromAssemblyPath(Path.GetFullPath(assemblyPath));
        ReloadBridge.SnapshotFingerprint();
    }

    internal static void Reload()
    {
        if (_assemblyPath == null)
            return;

        // WARNING: Unloading the AssemblyLoadContext (ALC) destroys all static
        // fields declared in the gameplay assembly. Any state held in static
        // variables (singletons, caches, event subscriptions, etc.) will be
        // silently lost. Ensure all persistent state is serialized via
        // ReloadBridge.SerializeAll before calling Unload(), and restored
        // afterwards via ReloadBridge.DeserializeAll.
        _context?.Unload();

        _context = new AssemblyLoadContext("GameplayScripts", isCollectible: true);
        ScriptRuntime.ClearManagedScriptFactories();
        _loadedAssembly = _context.LoadFromAssemblyPath(Path.GetFullPath(_assemblyPath));
    }
}
#endif
