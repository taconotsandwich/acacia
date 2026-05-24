using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class NativeLibraryResolver
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, string> PluginLibraryMap = new(StringComparer.Ordinal);
    private static bool _installed;

    // W7: cached "is the host process the acacia runtime?" probe. We use the
    // presence of `acacia_get_last_error` on the main program handle as the
    // signal -- it's a primitive shipped by `acacia-scripting-core` that
    // every runtime FFI bundle exports. When this is false (e.g. running
    // under `dotnet test`), `acacia_ffi` requests resolve to the
    // `libacacia_net.so` cdylib instead, which statically links
    // `acacia-scripting-core` and carries the same primitive plus the
    // network ABI.
    private static readonly Lazy<bool> _mainProgramHasFfi = new(() =>
    {
        return NativeLibrary.TryGetExport(
            NativeLibrary.GetMainProgramHandle(),
            "acacia_get_last_error",
            out _);
    });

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
        // W7: network FFI ships as its own cdylib (`libacacia_net.so` /
        // `acacia_net.dll` / `libacacia_net.dylib`) so dotnet-test hosts can
        // load it by name without the runtime aggregate being present.
        // Try the file-on-disk path first; fall back to the main program
        // handle so production-runtime hosts (which link the cdylib into the
        // runtime binary, see `acacia-runtime/Cargo.toml`) still resolve.
        if (libraryName == "acacia_net")
        {
            if (NativeLibrary.TryLoad("acacia_net", typeof(NativeMethods).Assembly, searchPath, out IntPtr handle))
                return handle;
            return NativeLibrary.GetMainProgramHandle();
        }

        // W7: when running inside `dotnet test` (or any non-runtime host),
        // the main program does not carry the `acacia_ffi` symbol set,
        // so `GetMainProgramHandle()` returns a handle whose dlsym
        // lookups all miss. The `acacia-net` cdylib statically links
        // `acacia-scripting-core` (where `acacia_get_last_error` /
        // `acacia_clear_error` live) and carries the network ABI; the
        // NetworkingIntegrationTests subset is fully resolvable through
        // it. In production the main program (`libacacia_runtime.so`)
        // carries the full FFI bundle (audio, entity, asset, etc.) that
        // `libacacia_net.so` does not, so we MUST prefer the main
        // program when it's present. The `_mainProgramHasFfi` probe
        // decides which world we live in once per process.
        if (libraryName == "acacia_ffi")
        {
            if (_mainProgramHasFfi.Value)
                return NativeLibrary.GetMainProgramHandle();

            if (NativeLibrary.TryLoad("acacia_net", typeof(NativeMethods).Assembly, searchPath, out IntPtr netHandle))
                return netHandle;
            return NativeLibrary.GetMainProgramHandle();
        }

        string? path;
        lock (Gate)
        {
            PluginLibraryMap.TryGetValue(libraryName, out path);
        }

        return path == null ? IntPtr.Zero : NativeLibrary.Load(path);
    }
}
