#if ACACIA_EDITOR
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using Acacia.Engine.Http;
#endif

namespace Acacia.Engine;

/// <summary>
/// Manages loading and hot-reloading of the gameplay script assembly via a collectible AssemblyLoadContext.
/// </summary>
internal static partial class GameplayAssemblyLoader
{
    private static AssemblyLoadContext? _context;
    private static string? _assemblyPath;
    private static Assembly? _loadedAssembly;

    internal static Assembly? LoadedAssembly => _loadedAssembly;

    internal static void Initialize(string assemblyPath)
    {
        Shutdown();
        _assemblyPath = assemblyPath;
        try
        {
            LoadGameplayAssembly(assemblyPath);
            ReloadBridge.SnapshotFingerprint();
        }
        catch
        {
            if (_context is null)
            {
                _assemblyPath = null;
                ScriptRuntime.ClearFieldMapCandidatePaths();
            }
            throw;
        }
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
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT
        // The reloaded scripts start a new input session: contexts the old
        // scripts pushed must not outlive them.
        InputSession.End();
#endif
        ReleaseGameplayAssembly();
        LoadGameplayAssembly(_assemblyPath);
    }

    internal static void Shutdown()
    {
        if (_context != null)
            Zones.ZoneDeclarations.Unload();
        ReleaseGameplayAssembly();
        DataBridge.ClearCache();
        _assemblyPath = null;
        ScriptRuntime.ClearFieldMapCandidatePaths();
    }

    private static void LoadGameplayAssembly(string assemblyPath)
    {
        AddAssemblyFieldMapPath(assemblyPath);
        var context = new GameplayAssemblyLoadContext(assemblyPath);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        HttpTypeRegistry.BeginGameplayScope(context);
#endif
        _context = context;
        try
        {
            ScriptRuntime.ClearManagedScriptFactories();
            Zones.ZoneDeclarations.ClearDeclarations();
            ScriptReferenceRuntime.ResetForReload();
            GeneratedReferenceFactoryRegistration.RegisterAll();
            ScriptRuntime.ResetFieldMapLoadState();
            ScriptSerializer.ClearGeneratedBindings();
            _loadedAssembly = context.LoadFromAssemblyPath(Path.GetFullPath(assemblyPath));
            RunRuntimeBootstrap(_loadedAssembly);
            DataBridge.RehydrateGameplayAssets();
        }
        catch (Exception loadFailure)
        {
            try
            {
                ReleaseGameplayAssembly();
            }
            catch (Exception cleanupFailure)
            {
                throw new AggregateException(
                    "Gameplay assembly loading and cleanup both failed.",
                    loadFailure,
                    cleanupFailure
                );
            }
            throw;
        }
    }

    private static void ReleaseGameplayAssembly()
    {
        AssemblyLoadContext? context = _context;
        if (context is null)
        {
            _loadedAssembly = null;
            ScriptRuntime.ClearManagedScriptFactories();
            ScriptReferenceRuntime.ResetForReload();
            GeneratedReferenceFactoryRegistration.RegisterAll();
            ScriptRuntime.ResetFieldMapLoadState();
            ScriptSerializer.ClearGeneratedBindings();
            return;
        }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        ServerHttp.ReleaseGameplayAssembly();
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_BEHAVIOR
        Behavior.BehaviorTaskRegistry.ReleaseGameplayAssembly(context);
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_UI
        UI.UIPresentation.ReleaseGameplayAssembly(context);
#endif
        DataBridge.ReleaseGameplayAssembly(context);
        ScriptRuntime.ClearManagedScriptFactories();
        ScriptReferenceRuntime.ResetForReload();
        GeneratedReferenceFactoryRegistration.RegisterAll();
        ScriptRuntime.ResetFieldMapLoadState();
        ScriptSerializer.ClearGeneratedBindings();
        _loadedAssembly = null;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        HttpTypeRegistry.EndGameplayScope(context);
#endif
        _context = null;
        context.Unload();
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
            BindingFlags.Static | BindingFlags.NonPublic
        );

        if (initialize == null)
            throw new InvalidOperationException(
                "GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged was not found."
            );

        // A message left by an earlier bootstrap belongs to that failure.
        ManagedBootstrapError.Take();
        var result = initialize.Invoke(null, null);
        if (result is not int rc || rc != 0)
        {
            var detail = ManagedBootstrapError.Take();
            var suffix = string.IsNullOrWhiteSpace(detail) ? "" : System.Environment.NewLine + detail;
            throw new InvalidOperationException(
                $"GeneratedRuntimeBootstrap.InitializeForAcaciaHostManaged failed with code {result ?? "<null>"}."
                    + suffix
            );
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

            Assembly? loadedAssembly = FindReusableLoadedAssembly(assemblyName);
            if (loadedAssembly is not null)
                return loadedAssembly;

            var dependencyPath = _resolver.ResolveAssemblyToPath(assemblyName);
            return dependencyPath == null ? null : LoadFromAssemblyPath(dependencyPath);
        }
    }

    internal static Assembly? ResolveHostAssemblyOverrideForTesting(AssemblyName assemblyName) =>
        ResolveHostAssemblyOverride(assemblyName);

    internal static Assembly? FindReusableLoadedAssemblyForTesting(AssemblyName assemblyName) =>
        FindReusableLoadedAssembly(assemblyName);

    /// <summary>
    /// A loaded assembly the gameplay context may share instead of loading its own copy: one
    /// the host itself holds, in the default context or in the host engine's context. An
    /// assembly some other component loaded into a context of its own, such as a game library
    /// a packaged player's entry assembly reached through hostfxr, is bound to that context's
    /// copy of the engine. Sharing it would register its scripts with an engine this session
    /// never began a registration on, so the gameplay context loads its own copy instead.
    /// </summary>
    private static Assembly? FindReusableLoadedAssembly(AssemblyName assemblyName)
    {
        AssemblyLoadContext? hostContext = AssemblyLoadContext.GetLoadContext(typeof(ScriptRuntime).Assembly);
        foreach (Assembly assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            if (assembly.IsCollectible || !AssemblyName.ReferenceMatchesDefinition(assembly.GetName(), assemblyName))
            {
                continue;
            }

            AssemblyLoadContext? owner = AssemblyLoadContext.GetLoadContext(assembly);
            if (
                owner is null
                || ReferenceEquals(owner, AssemblyLoadContext.Default)
                || ReferenceEquals(owner, hostContext)
            )
            {
                return assembly;
            }
        }
        return null;
    }

    private static Assembly? ResolveHostAssemblyOverride(AssemblyName assemblyName)
    {
        var hostEngine = typeof(ScriptRuntime).Assembly;
        return string.Equals(assemblyName.Name, hostEngine.GetName().Name, StringComparison.Ordinal)
            ? hostEngine
            : null;
    }
}
#endif
