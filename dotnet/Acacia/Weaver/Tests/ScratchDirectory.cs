using System.Collections.Concurrent;

namespace Acacia.Weaver.Tests;

/// <summary>
/// Creates the scratch folders the weaver tests stage fixtures in, under the
/// system temp directory, and removes every one of them when the test
/// process exits. A fixture builder hands back only a path inside its folder,
/// so the folder outlives the builder and is removed once, at the end of the
/// run, on pass or fail.
/// </summary>
internal static class ScratchDirectory
{
    private static readonly ConcurrentBag<string> Created = new();

    static ScratchDirectory()
    {
        AppDomain.CurrentDomain.ProcessExit += (_, _) => RemoveAll();
    }

    /// <summary>Creates an empty folder named <paramref name="prefix"/> plus a fresh GUID.</summary>
    public static string Create(string prefix)
    {
        string path = Path.Combine(Path.GetTempPath(), prefix + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(path);
        Created.Add(path);
        return path;
    }

    private static void RemoveAll()
    {
        foreach (string path in Created)
        {
            if (Directory.Exists(path))
            {
                Directory.Delete(path, recursive: true);
            }
        }
    }
}
