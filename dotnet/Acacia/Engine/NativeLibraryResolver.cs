using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class NativeLibraryResolver
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, string> PluginLibraryMap = new(StringComparer.Ordinal);
    private static bool _installed;

    // Cached "is the host process the acacia FFI provider?" probe.
    //
    // We probe for `acacia_ffi_main_program_marker`, a sentinel function
    // defined in `acacia-scripting-core` whose only job is to be probed.
    // Hosts that own the live FFI surface (the one whose WORLD_CONTEXT the
    // Rust runtime drives) must explicitly retain this symbol from their
    // `retain_managed_pinvoke_exports` so the linker keeps it in the
    // dynamic symbol table. See crates/acacia-scripting-core/src/host_marker.rs.
    //
    // Previously we probed `acacia_get_last_error`, which worked for the
    // production runtime binary but failed for Rust integration tests:
    // the test binary statically linked the FFI but did not reference
    // `acacia_get_last_error` from any retained code path, so the linker
    // DCE'd it. The resolver then fell back to `libacacia_net.dylib` in
    // `target/debug/`, which has its own copy of `WORLD_CONTEXT` that the
    // test never sets. Every FFI call needing the world returned
    // "Entity X is not alive."
    //
    // The dedicated sentinel cannot be DCE'd from any host that has the
    // single-line retain, so the probe is now load-bearing and explicit.
    private static readonly Lazy<bool> _mainProgramHasFfi = new(() =>
    {
        return NativeLibrary.TryGetExport(
            NativeLibrary.GetMainProgramHandle(),
            "acacia_ffi_main_program_marker",
            out _);
    });

    internal static bool MainProgramHasFfi => _mainProgramHasFfi.Value;

    private static readonly Lazy<bool> _mainProgramHasNativeRegistrationFfi = new(() =>
    {
        if (!_mainProgramHasFfi.Value)
            return false;

        return NativeLibrary.TryGetExport(
            NativeLibrary.GetMainProgramHandle(),
            "acacia_data_register_type",
            out _);
    });

    internal static bool MainProgramHasNativeRegistrationFfi =>
        _mainProgramHasNativeRegistrationFfi.Value;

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
