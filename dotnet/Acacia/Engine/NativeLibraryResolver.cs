using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class NativeLibraryResolver
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, string> PluginLibraryMap = new(StringComparer.Ordinal);
    private static bool _installed;

    internal static void EnsureInstalled()
    {
        lock (Gate)
        {
            if (_installed)
                return;

            NativeLibrary.SetDllImportResolver(
                typeof(NativeMethods).Assembly,
                static (libraryName, _, searchPath) => Resolve(libraryName, searchPath));
            _installed = true;
        }
    }

    internal static void RegisterPluginLibrary(string name, string path)
    {
        EnsureInstalled();

        lock (Gate)
        {
            PluginLibraryMap[name] = path;
        }
    }

    internal static void UnregisterPluginLibrary(string name)
    {
        lock (Gate)
        {
            PluginLibraryMap.Remove(name);
        }
    }

    private static IntPtr Resolve(string libraryName, DllImportSearchPath? searchPath)
    {
        if (libraryName == "acacia_ffi")
            return NativeLibrary.GetMainProgramHandle();

        string? path;
        lock (Gate)
        {
            PluginLibraryMap.TryGetValue(libraryName, out path);
        }

        return path == null ? IntPtr.Zero : NativeLibrary.Load(path);
    }
}
