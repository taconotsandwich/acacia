#if ACACIA_EDITOR
using System.Collections.Immutable;
using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Runtime.InteropServices;
using System.Runtime.Loader;

namespace Acacia.Engine;

/// <summary>
/// Loads code the editor rebuilds while it runs, from the bytes its files hold at the load.
/// The runtime shares one image between all loads of a path while any of them is alive, and the
/// context a reload replaces still is, so a load by path would run the code from before the
/// rebuild. An assembly loaded from bytes has an empty <see cref="Assembly.Location"/>, so what
/// the runtime would look for beside its file is found here.
/// <para>
/// The runtime holds a context until its assemblies are collected. A context that holds one of
/// them itself is therefore never freed: it gives them out and keeps none.
/// </para>
/// </summary>
internal abstract class RebuiltCodeLoadContext : AssemblyLoadContext
{
    private readonly AssemblyDependencyResolver[] _resolvers;
    private readonly Dictionary<Guid, string> _mismatchedSymbols = new();
    private readonly HashSet<string> _folders = new(StringComparer.Ordinal);

    protected RebuiltCodeLoadContext(string name, IEnumerable<string> assemblyPaths)
        : base(name, isCollectible: true)
    {
        _resolvers = assemblyPaths.Select(path => new AssemblyDependencyResolver(path)).ToArray();
    }

    /// <summary>
    /// The paths of the assemblies loaded without symbols because the symbol file beside them
    /// is of another build, by the id of their module, which each build gives anew.
    /// </summary>
    internal IReadOnlyDictionary<Guid, string> MismatchedSymbols => _mismatchedSymbols;

    /// <summary>The assembly the host shares with this context under a name, if it does.</summary>
    protected abstract Assembly? FindShared(AssemblyName assemblyName);

    protected Assembly? FindLoaded(AssemblyName assemblyName) =>
        Assemblies.FirstOrDefault(assembly =>
        {
            AssemblyName loaded = assembly.GetName();
            return AssemblyName.ReferenceMatchesDefinition(loaded, assemblyName)
                && string.Equals(
                    loaded.CultureName ?? string.Empty,
                    assemblyName.CultureName ?? string.Empty,
                    StringComparison.OrdinalIgnoreCase
                );
        });

    protected virtual string? DependencyPath(AssemblyName assemblyName) =>
        _resolvers
            .Select(resolver => resolver.ResolveAssemblyToPath(assemblyName))
            .FirstOrDefault(path => path != null);

    /// <summary>
    /// Loads an assembly with its symbols, from <paramref name="image"/> when the caller has
    /// read the file already.
    /// </summary>
    protected Assembly LoadFile(string path, byte[]? image = null)
    {
        string folder = Path.GetDirectoryName(path)!;
        _folders.Add(folder);
        image ??= File.ReadAllBytes(path);
        byte[]? symbols = ReadSymbols(path, image);
        Assembly assembly = LoadFromStream(
            new MemoryStream(image, writable: false),
            symbols is null ? null : new MemoryStream(symbols, writable: false)
        );

        // A retained callback may first touch a helper after a failed rebuild.
        // Load its private reference closure now, while every DLL belongs to
        // this build, instead of reading mutable output paths on first use.
        foreach (AssemblyName reference in assembly.GetReferencedAssemblies())
        {
            Load(reference);
        }

        string satellite = $"{assembly.GetName().Name}.resources.dll";
        foreach (string culture in Directory.EnumerateDirectories(folder))
        {
            string satellitePath = Path.Combine(culture, satellite);
            if (File.Exists(satellitePath))
            {
                LoadFile(satellitePath);
            }
        }

        return assembly;
    }

    protected override Assembly? Load(AssemblyName assemblyName)
    {
        Assembly? loaded = FindShared(assemblyName) ?? FindLoaded(assemblyName);
        if (loaded is not null)
        {
            return loaded;
        }

        string? path = DependencyPath(assemblyName);
        return path is null ? null : LoadFile(path);
    }

    protected override nint LoadUnmanagedDll(string unmanagedDllName)
    {
        IEnumerable<string?> named = _resolvers.Select(resolver =>
            resolver.ResolveUnmanagedDllToPath(unmanagedDllName)
        );
        IEnumerable<string> beside = _folders
            .SelectMany(folder => NativeFileNames(unmanagedDllName).Select(name => Path.Combine(folder, name)))
            .Where(File.Exists);
        string? path = named.Concat(beside).FirstOrDefault(found => found is not null);
        return path is null ? nint.Zero : LoadUnmanagedDllFromPath(path);
    }

    /// <summary>The files the runtime looks for beside an assembly that imports a native library.</summary>
    private static string[] NativeFileNames(string library)
    {
        if (OperatingSystem.IsWindows())
        {
            return new[] { library + ".dll", library };
        }

        string file = library + (OperatingSystem.IsMacOS() ? ".dylib" : ".so");
        return new[] { file, "lib" + file, library, "lib" + library };
    }

    /// <summary>
    /// The symbols to load <paramref name="image"/> with. There are none to pass when it carries
    /// its own, when no file is beside it, or when that file is of another build: the runtime
    /// takes the symbols it is given without a check, and would name wrong lines.
    /// </summary>
    private byte[]? ReadSymbols(string path, byte[] image)
    {
        using var file = new PEReader(ImmutableCollectionsMarshal.AsImmutableArray(image));
        MetadataReader metadata = file.GetMetadataReader();
        ImmutableArray<DebugDirectoryEntry> debug = file.ReadDebugDirectory();
        DebugDirectoryEntry named = debug.FirstOrDefault(entry => entry.IsPortableCodeView);
        string symbolsPath = Path.ChangeExtension(path, ".pdb");
        if (
            !named.IsPortableCodeView
            || debug.Any(entry => entry.Type == DebugDirectoryEntryType.EmbeddedPortablePdb)
            || !File.Exists(symbolsPath)
        )
        {
            return null;
        }

        byte[] symbols = File.ReadAllBytes(symbolsPath);
        if (SymbolsId(symbols) == new BlobContentId(file.ReadCodeViewDebugDirectoryData(named).Guid, named.Stamp))
        {
            return symbols;
        }

        _mismatchedSymbols[metadata.GetGuid(metadata.GetModuleDefinition().Mvid)] = path;
        return null;
    }

    private static BlobContentId SymbolsId(byte[] symbols)
    {
        try
        {
            using MetadataReaderProvider provider = MetadataReaderProvider.FromPortablePdbImage(
                ImmutableCollectionsMarshal.AsImmutableArray(symbols)
            );
            return provider.GetMetadataReader().DebugMetadataHeader is { } header
                ? new BlobContentId(header.Id)
                : default;
        }
        catch (BadImageFormatException)
        {
            // A build is still writing the file, so it belongs to no assembly yet.
            return default;
        }
    }
}
#endif
