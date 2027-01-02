using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Runs the <c>GeneratedRuntimeBootstrap</c> the source generator emits into a game's
/// entry assembly: it registers the game's scripts, data types, serializers and input
/// layouts with the engine.
/// </summary>
internal static class RuntimeBootstrap
{
    private const string TypeName = "Acacia.Engine.GeneratedRuntimeBootstrap";

    /// <summary>
    /// The game entry assemblies this process has loaded: the gameplay assembly the
    /// editor host loaded, or else every assembly of the default load context that holds
    /// a generated bootstrap. An assembly in another load context belongs to whoever
    /// loaded it there.
    /// </summary>
    internal static IReadOnlyList<Assembly> LoadedGames()
    {
#if ACACIA_EDITOR
        if (GameplayAssemblyLoader.LoadedAssembly is { } gameplay)
            return [gameplay];
#endif
        return AssemblyLoadContext
            .Default.Assemblies.Where(assembly => assembly.GetType(TypeName, throwOnError: false) is not null)
            .ToArray();
    }

    /// <summary>
    /// Run the bootstrap of the game entry assembly <paramref name="assembly"/>. Every
    /// registration it makes is the same each run, so a host may run it again.
    /// </summary>
    /// <exception cref="InvalidOperationException">The bootstrap is missing or failed.</exception>
    internal static void Run(Assembly assembly)
    {
        var bootstrap = assembly.GetType(TypeName, throwOnError: true)!;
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
}
