using System.Collections.Generic;
using System.IO;
using Mono.Cecil;

namespace Acacia.Weaver;

/// <summary>
/// A Cecil assembly resolver fed exclusively by explicit reference paths.
/// </summary>
/// <remarks>
/// Directory probing (the default resolver's habit of walking the target's own
/// folder and the GAC) is deliberately avoided: the build passes the exact
/// <c>@(ReferencePath)</c> set the compiler used, so the weaver resolves against
/// the same assemblies the C# compiler saw and nothing else. Each reference's
/// containing directory is registered as a search directory, and the target
/// assembly's own directory is added so a self-referencing module resolves.
/// </remarks>
public sealed class WeaverAssemblyResolver : DefaultAssemblyResolver
{
    public WeaverAssemblyResolver(string targetDirectory, IEnumerable<string> referencePaths)
    {
        // DefaultAssemblyResolver seeds itself with the base directory; drop it so
        // resolution is governed only by the directories we add below.
        foreach (var directory in GetSearchDirectories())
        {
            RemoveSearchDirectory(directory);
        }

        var seen = new HashSet<string>();
        AddDirectory(targetDirectory, seen);
        foreach (var reference in referencePaths)
        {
            var directory = Path.GetDirectoryName(Path.GetFullPath(reference));
            if (!string.IsNullOrEmpty(directory))
            {
                AddDirectory(directory, seen);
            }
        }
    }

    private void AddDirectory(string directory, HashSet<string> seen)
    {
        var full = Path.GetFullPath(directory);
        if (Directory.Exists(full) && seen.Add(full))
        {
            AddSearchDirectory(full);
        }
    }
}
