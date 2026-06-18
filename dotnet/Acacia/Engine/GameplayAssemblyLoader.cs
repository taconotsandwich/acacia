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
        _context = new GameplayAssemblyLoadContext(assemblyPath);
        ScriptRuntime.ClearManagedScriptFactories();
        _loadedAssembly = _context.LoadFromAssemblyPath(Path.GetFullPath(assemblyPath));
        RunRuntimeBootstrap(_loadedAssembly);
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

        _context = new GameplayAssemblyLoadContext(_assemblyPath);
        ScriptRuntime.ClearManagedScriptFactories();
        _loadedAssembly = _context.LoadFromAssemblyPath(Path.GetFullPath(_assemblyPath));
        RunRuntimeBootstrap(_loadedAssembly);
    }

    private static void RunRuntimeBootstrap(Assembly assembly)
    {
        var bootstrap = assembly.GetType("Acacia.Engine.GeneratedRuntimeBootstrap", throwOnError: true)!;
        var initialize = bootstrap.GetMethod(
            "InitializeForAcaciaHostManaged",
            BindingFlags.Static | BindingFlags.NonPublic);

        if (initialize == null)
            throw new InvalidOperationException(
                "GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged was not found.");

        var result = initialize.Invoke(null, null);
        if (result is not int rc || rc != 0)
            throw new InvalidOperationException(
                $"GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged failed with code {result ?? "<null>"}.");
    }

    private sealed class GameplayAssemblyLoadContext : AssemblyLoadContext
    {
        private readonly AssemblyDependencyResolver _resolver;

        internal GameplayAssemblyLoadContext(string assemblyPath)
            : base("GameplayScripts", isCollectible: true)
        {
            _resolver = new AssemblyDependencyResolver(Path.GetFullPath(assemblyPath));
        }

        protected override Assembly? Load(AssemblyName assemblyName)
        {
            foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
            {
                if (AssemblyName.ReferenceMatchesDefinition(assembly.GetName(), assemblyName))
                    return assembly;
            }

            var dependencyPath = _resolver.ResolveAssemblyToPath(assemblyName);
            return dependencyPath == null ? null : LoadFromAssemblyPath(dependencyPath);
        }
    }
}
#endif
