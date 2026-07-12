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
        Shutdown();
        _assemblyPath = assemblyPath;
        AddAssemblyFieldMapPath(assemblyPath);
        _context = new GameplayAssemblyLoadContext(assemblyPath);
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptReferenceRuntime.ResetForReload();
        GeneratedReferenceFactoryRegistration.RegisterAll();
        ScriptRuntime.ResetFieldMapLoadState();
        ScriptSerializer.ClearGeneratedBindings();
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
        AddAssemblyFieldMapPath(_assemblyPath);
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptReferenceRuntime.ResetForReload();
        GeneratedReferenceFactoryRegistration.RegisterAll();
        ScriptRuntime.ResetFieldMapLoadState();
        ScriptSerializer.ClearGeneratedBindings();
        _loadedAssembly = _context.LoadFromAssemblyPath(Path.GetFullPath(_assemblyPath));
        RunRuntimeBootstrap(_loadedAssembly);
    }

    internal static void Shutdown()
    {
        _loadedAssembly = null;
        _assemblyPath = null;
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptReferenceRuntime.ResetForReload();
        GeneratedReferenceFactoryRegistration.RegisterAll();
        ScriptRuntime.ResetFieldMapLoadState();
        ScriptRuntime.ClearFieldMapCandidatePaths();
        ScriptSerializer.ClearGeneratedBindings();
        _context?.Unload();
        _context = null;
    }

    private static void AddAssemblyFieldMapPath(string assemblyPath)
    {
        var fullPath = Path.GetFullPath(assemblyPath);
        var assemblyDirectory = Path.GetDirectoryName(fullPath);
        if (string.IsNullOrWhiteSpace(assemblyDirectory))
            return;

        ScriptRuntime.AddFieldMapCandidatePath(Path.Combine(assemblyDirectory, "field_map.bin"));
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
        {
            var detail = Environment.GetEnvironmentVariable("ACACIA_MANAGED_BOOTSTRAP_ERROR");
            var suffix = string.IsNullOrWhiteSpace(detail) ? "" : Environment.NewLine + detail;
            throw new InvalidOperationException(
                $"GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged failed with code {result ?? "<null>"}."
                + suffix);
        }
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
            var hostOverride = ResolveHostAssemblyOverride(assemblyName);
            if (hostOverride != null)
                return hostOverride;

            foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
            {
                if (AssemblyName.ReferenceMatchesDefinition(assembly.GetName(), assemblyName))
                    return assembly;
            }

            var dependencyPath = _resolver.ResolveAssemblyToPath(assemblyName);
            return dependencyPath == null ? null : LoadFromAssemblyPath(dependencyPath);
        }
    }

    internal static Assembly? ResolveHostAssemblyOverrideForTesting(AssemblyName assemblyName) =>
        ResolveHostAssemblyOverride(assemblyName);

    private static Assembly? ResolveHostAssemblyOverride(AssemblyName assemblyName)
    {
        var hostEngine = typeof(ScriptRuntime).Assembly;
        return string.Equals(
            assemblyName.Name,
            hostEngine.GetName().Name,
            StringComparison.Ordinal)
            ? hostEngine
            : null;
    }
}
#endif
