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
    private static GameplayAssemblyLoadContext? _context;
    private static (GameplayAssemblyLoadContext Context, Assembly Game)? _rebuilt;
    private static string? _assemblyPath;
    private static Assembly? _loadedAssembly;

    internal static Assembly? LoadedAssembly => _loadedAssembly;

    /// <summary>The file the gameplay assembly is loaded from. The assembly itself names none.</summary>
    internal static string? AssemblyPath => _assemblyPath;

    internal static void Initialize(string assemblyPath)
    {
        Shutdown();
        _assemblyPath = assemblyPath;
        try
        {
            StartGameplayAssembly(assemblyPath, LoadBuild(assemblyPath, running: null));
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

    /// <summary>
    /// Loads the rebuilt gameplay assembly beside the one that runs, for <see cref="Reload"/>
    /// to switch to. None of its code runs yet, so a build that cannot be loaded changes
    /// nothing in Play.
    /// </summary>
    internal static void LoadRebuilt()
    {
        if (_assemblyPath == null)
            return;

        DropRebuilt();
        _rebuilt = LoadBuild(_assemblyPath, _context);
    }

    internal static void Reload()
    {
        if (_assemblyPath == null)
            return;

        (GameplayAssemblyLoadContext, Assembly) rebuilt = _rebuilt
            ?? throw new InvalidOperationException("A reload loads the rebuilt gameplay assembly first.");
        _rebuilt = null;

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
        StartGameplayAssembly(_assemblyPath, rebuilt);
    }

    internal static void Shutdown()
    {
        if (_context != null)
            ZoneDeclarations.Unload();
        DropRebuilt();
        ReleaseGameplayAssembly();
        DataBridge.ClearCache();
        _assemblyPath = null;
        ScriptRuntime.ClearFieldMapCandidatePaths();
    }

    /// <summary>
    /// Loads a whole build into a context of its own. A build may be writing its files, so for
    /// a reload an assembly and the symbols beside it must be of one build. The game
    /// <paramref name="running"/> holds may use a library that came with the symbols of
    /// another build, and that library stays as it was.
    /// </summary>
    internal static (GameplayAssemblyLoadContext Context, Assembly Game) LoadBuild(
        string assemblyPath,
        GameplayAssemblyLoadContext? running
    )
    {
        var build = new GameplayAssemblyLoadContext(Path.GetFullPath(assemblyPath));
        try
        {
            Assembly game = build.LoadGame();
            foreach ((Guid module, string path) in build.MismatchedSymbols)
            {
                if (running is not null && !running.MismatchedSymbols.ContainsKey(module))
                {
                    throw new InvalidDataException(
                        $"'{path}' and the symbols beside it are of different builds. Build the scripts again."
                    );
                }
            }
            return (build, game);
        }
        catch
        {
            build.Unload();
            throw;
        }
    }

    internal static void DropRebuilt()
    {
        _rebuilt?.Context.Unload();
        _rebuilt = null;
    }

    private static void StartGameplayAssembly(
        string assemblyPath,
        (GameplayAssemblyLoadContext Context, Assembly Game) build
    )
    {
        (GameplayAssemblyLoadContext context, Assembly game) = build;
        AddAssemblyFieldMapPath(assemblyPath);
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
        HttpTypeRegistry.BeginGameplayScope(context);
#endif
        _context = context;
        try
        {
            ScriptRuntime.ClearManagedScriptFactories();
            ZoneDeclarations.ClearDeclarations();
            ScriptReferenceRuntime.ResetForReload();
            GeneratedReferenceFactoryRegistration.RegisterAll();
            ScriptRuntime.ResetFieldMapLoadState();
            ScriptSerializer.ClearGeneratedBindings();
            _loadedAssembly = game;
            RuntimeBootstrap.Run(game);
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
        BehaviorTaskRegistry.ReleaseGameplayAssembly(context);
#endif
        DataBridge.ReleaseGameplayAssembly(context);
        ProjectSettings.ReleaseGameplayAssembly(context);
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

    internal sealed class GameplayAssemblyLoadContext : RebuiltCodeLoadContext
    {
        private readonly string _path;

        internal GameplayAssemblyLoadContext(string assemblyPath)
            : base("GameplayScripts", new[] { assemblyPath })
        {
            _path = assemblyPath;
        }

        internal Assembly LoadGame() => LoadFile(_path);

        protected override Assembly? FindShared(AssemblyName assemblyName) =>
            ResolveHostAssemblyOverride(assemblyName) ?? FindReusableLoadedAssembly(assemblyName);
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
