using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class EditorPluginLoadContext : AssemblyLoadContext
{
    private readonly AssemblyDependencyResolver[] _resolvers;
    private readonly string[] _directories;

    internal EditorPluginLoadContext(IReadOnlyList<string> pluginPaths)
        : base("EditorPlugins", isCollectible: true)
    {
        var paths = pluginPaths.Select(ValidatePath).ToArray();
        _resolvers = paths.Select(path => new AssemblyDependencyResolver(path)).ToArray();
        _directories = paths.Select(path => Path.GetDirectoryName(path)!).Distinct(StringComparer.Ordinal).ToArray();
    }

    internal Assembly LoadPlugin(string path) => LoadPlugin(path, image: null);

    /// <summary>
    /// Loads <paramref name="path"/> from <paramref name="image"/>, its already verified bytes, when given.
    /// </summary>
    internal Assembly LoadPlugin(string path, byte[]? image)
    {
        var fullPath = ValidatePath(path);
        var name = AssemblyName.GetAssemblyName(fullPath);
        var shared = SharedContract(name);
        if (shared is not null)
        {
            return shared;
        }

        var loaded = Assemblies.FirstOrDefault(assembly =>
            AssemblyName.ReferenceMatchesDefinition(assembly.GetName(), name)
        );
        if (loaded is not null)
        {
            return loaded;
        }

        using Stream stream = image is null ? File.OpenRead(fullPath) : new MemoryStream(image, writable: false);
        var plugin = LoadFromStream(stream);
        // A retained callback may first touch a helper after a failed rebuild.
        // Load its private reference closure now, while every DLL belongs to
        // this build, instead of reading mutable output paths on first use.
        foreach (var reference in plugin.GetReferencedAssemblies())
        {
            if (SharedContract(reference) is null && DependencyPath(reference) is { } dependency)
            {
                LoadPlugin(dependency);
            }
        }

        return plugin;
    }

    protected override Assembly? Load(AssemblyName assemblyName)
    {
        var shared = SharedContract(assemblyName);
        if (shared is not null)
        {
            return shared;
        }

        var path = DependencyPath(assemblyName);
        return path is null ? null : LoadPlugin(path);
    }

    private string? DependencyPath(AssemblyName assemblyName)
    {
        foreach (var resolver in _resolvers)
        {
            var path = resolver.ResolveAssemblyToPath(assemblyName);
            if (path is not null)
            {
                return path;
            }
        }

        foreach (var directory in _directories)
        {
            var path = Path.Combine(directory, $"{assemblyName.Name}.dll");
            if (File.Exists(path))
            {
                return path;
            }
        }

        return null;
    }

    protected override nint LoadUnmanagedDll(string unmanagedDllName)
    {
        // Editor code in an assembly with no scripts has no generated import
        // resolver, and reaches the project's native plugins here.
        if (NativeLibraryResolver.TryGetPluginPath(unmanagedDllName, out var plugin) && plugin is not null)
        {
            return LoadUnmanagedDllFromPath(plugin);
        }

        foreach (var resolver in _resolvers)
        {
            var path = resolver.ResolveUnmanagedDllToPath(unmanagedDllName);
            if (path is not null)
            {
                return LoadUnmanagedDllFromPath(path);
            }
        }

        return nint.Zero;
    }

    private static Assembly? SharedContract(AssemblyName requested)
    {
        foreach (var assembly in new[] { typeof(EditorDeclarationTable).Assembly, typeof(Entity).Assembly })
        {
            if (AssemblyName.ReferenceMatchesDefinition(assembly.GetName(), requested))
            {
                return assembly;
            }
        }

        return null;
    }

    private static string ValidatePath(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            throw new InvalidOperationException("Editor plugin assembly path cannot be empty.");
        }

        var fullPath = Path.GetFullPath(path);
        if (!File.Exists(fullPath))
        {
            throw new FileNotFoundException("Editor plugin assembly was not found.", fullPath);
        }

        return fullPath;
    }
}
