using System.Reflection;
using Acacia.Editor.CompilerServices;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class EditorPluginLoadContext : RebuiltCodeLoadContext
{
    private readonly string[] _directories;

    internal EditorPluginLoadContext(IReadOnlyList<string> pluginPaths)
        : base("EditorPlugins", pluginPaths.Select(ValidatePath))
    {
        _directories = pluginPaths
            .Select(path => Path.GetDirectoryName(ValidatePath(path))!)
            .Distinct(StringComparer.Ordinal)
            .ToArray();
    }

    internal Assembly LoadPlugin(string path) => LoadPlugin(path, image: null);

    /// <summary>
    /// Loads <paramref name="path"/> from <paramref name="image"/>, its already verified bytes, when given.
    /// </summary>
    internal Assembly LoadPlugin(string path, byte[]? image)
    {
        var fullPath = ValidatePath(path);
        var name = AssemblyName.GetAssemblyName(fullPath);
        return FindShared(name) ?? FindLoaded(name) ?? LoadFile(fullPath, image);
    }

    protected override string? DependencyPath(AssemblyName assemblyName) =>
        base.DependencyPath(assemblyName)
        ?? _directories
            .Select(directory => Path.Combine(directory, $"{assemblyName.Name}.dll"))
            .FirstOrDefault(File.Exists);

    protected override nint LoadUnmanagedDll(string unmanagedDllName)
    {
        // Editor code in an assembly with no scripts has no generated import
        // resolver, and reaches the project's native plugins here.
        if (NativeLibraryResolver.TryGetPluginPath(unmanagedDllName, out var plugin) && plugin is not null)
        {
            return LoadUnmanagedDllFromPath(plugin);
        }

        return base.LoadUnmanagedDll(unmanagedDllName);
    }

    protected override Assembly? FindShared(AssemblyName requested)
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
