using Mono.Cecil;

namespace Acacia.Weaver;

/// <summary>
/// A Cecil assembly resolver that reads the files the C# compiler read.
/// </summary>
/// <remarks>
/// The build passes the exact <c>@(ReferencePath)</c> set the compiler used. An
/// assembly named by that set resolves to the listed file, whatever other file of
/// the same name lies beside the target or beside another reference. The assembly
/// being woven comes first, so its references to itself never reach a referenced
/// copy of it. The folders of those files are searched only for an assembly the
/// set does not name, such as a dependency of a prebuilt library that the compiler
/// did not need.
/// </remarks>
public sealed class WeaverAssemblyResolver : DefaultAssemblyResolver
{
    private readonly Dictionary<string, string> filesByAssemblyName = new(StringComparer.OrdinalIgnoreCase);

    public WeaverAssemblyResolver(string targetPath, IEnumerable<string> referencePaths)
    {
        // DefaultAssemblyResolver seeds itself with the base directory; drop it so
        // resolution is governed only by the files we add below.
        foreach (var directory in GetSearchDirectories())
        {
            RemoveSearchDirectory(directory);
        }

        var directories = new HashSet<string>();
        AddFile(targetPath, directories);
        foreach (var reference in referencePaths)
        {
            AddFile(reference, directories);
        }
    }

    public override AssemblyDefinition Resolve(AssemblyNameReference name, ReaderParameters parameters)
    {
        if (!filesByAssemblyName.TryGetValue(name.Name, out var file))
        {
            return base.Resolve(name, parameters);
        }

        parameters.AssemblyResolver ??= this;
        return AssemblyDefinition.ReadAssembly(file, parameters);
    }

    private void AddFile(string path, HashSet<string> directories)
    {
        var full = Path.GetFullPath(path);
        filesByAssemblyName.TryAdd(Path.GetFileNameWithoutExtension(full), full);
        var directory = Path.GetDirectoryName(full);
        if (Directory.Exists(directory) && directories.Add(directory))
        {
            AddSearchDirectory(directory);
        }
    }
}
