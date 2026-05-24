using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class NativeLibraryResolver
{
    private static readonly object Gate = new();
    private static readonly Dictionary<string, string> PluginLibraryMap = new(StringComparer.Ordinal);

    // Assemblies that already have the plugin `Resolve` callback installed.
    //
    // `NativeLibrary.SetDllImportResolver` is PER-ASSEMBLY: a resolver set on
    // assembly A does not cover a `[DllImport("plugin")]` declared in assembly
    // B. It also throws if called twice for the same assembly, so we track the
    // set of installed assemblies and only register once each.
    private static readonly HashSet<System.Reflection.Assembly> _installed = new();
    private static IntPtr _acaciaFfiHandle;

    // Cached "is the host process the acacia FFI provider?" probe.
    //
    // We probe for `acacia_ffi_main_program_marker`, a marker function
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
    // The dedicated marker cannot be DCE'd from any host that has the
    // single-line retain, so the probe is now load-bearing and explicit.
    private static readonly Lazy<bool> _mainProgramHasFfi = new(() =>
    {
#if ACACIA_BROWSER
        return false;
#else
        return NativeLibrary.TryGetExport(
            NativeLibrary.GetMainProgramHandle(),
            "acacia_ffi_main_program_marker",
            out _);
#endif
    });

    internal static bool MainProgramHasFfi => _mainProgramHasFfi.Value;

    private static readonly Lazy<bool> _mainProgramHasNativeRegistrationFfi = new(() =>
    {
        // Desktop / iOS: the FFI (including the native registration surface) is
        // linked into the main program.
        if (_mainProgramHasFfi.Value)
        {
            return NativeLibrary.TryGetExport(
                NativeLibrary.GetMainProgramHandle(),
                "acacia_data_register_type",
                out _);
        }

        // `dotnet test` and other non-runtime hosts ship the `acacia_net`
        // cdylib, which carries only the networking ABI subset (no
        // `acacia_data_register_type`) and drives its own `WORLD_CONTEXT`.
        // They must keep registering managed factories only, so bail before
        // touching the runtime aggregate -- loading it here would route their
        // P/Invokes at a foreign world. The device build never ships
        // `acacia_net`, so this probe is false only off-device.
        if (NativeLibrary.TryLoad("acacia_net", typeof(NativeMethods).Assembly, null, out _))
            return false;

        // Android: the native registration FFI is exported by the
        // already-loaded `libacacia_runtime.so` (the NativeActivity's library).
        // The `app_process` main-program handle cannot see those symbols, so
        // resolve the runtime by soname -- mirrors the `acacia_ffi` resolution
        // in `Resolve`.
        return NativeLibrary.TryLoad("acacia_runtime", typeof(NativeMethods).Assembly, null, out IntPtr runtime)
            && NativeLibrary.TryGetExport(runtime, "acacia_data_register_type", out _);
    });

    internal static bool MainProgramHasNativeRegistrationFfi =>
        _mainProgramHasNativeRegistrationFfi.Value;

    internal static void EnsureInstalled()
    {
        EnsureInstalledFor(typeof(NativeMethods).Assembly);
    }

    /// <summary>
    /// Installs the plugin <see cref="Resolve"/> callback on <paramref name="assembly"/>,
    /// idempotently. Because <c>NativeLibrary.SetDllImportResolver</c> is scoped per
    /// assembly, this MUST be called from EACH assembly that declares a
    /// <c>[DllImport]</c> against a native plugin -- the engine assembly's resolver
    /// does not cover <c>[DllImport]</c>s in test or user game/script assemblies.
    /// User game/script assemblies wire this through a source-generated module
    /// initializer (a follow-up).
    /// </summary>
    internal static void EnsureInstalledFor(System.Reflection.Assembly assembly)
    {
#if ACACIA_BROWSER
        return;
#else
        if (OperatingSystem.IsBrowser())
            return;

        lock (Gate)
        {
            if (_installed.Contains(assembly))
                return;

            NativeLibrary.SetDllImportResolver(
                assembly,
                static (libraryName, _, searchPath) => Resolve(libraryName, searchPath));
            _installed.Add(assembly);
        }
#endif
    }

    internal static void RegisterPluginLibrary(string name, string path)
    {
        EnsureInstalled();

        lock (Gate)
        {
            PluginLibraryMap[name] = path;
        }
        PluginError.ClearCachedGetter(name);
    }

    internal static void UnregisterPluginLibrary(string name)
    {
        lock (Gate)
        {
            PluginLibraryMap.Remove(name);
        }
        PluginError.ClearCachedGetter(name);
    }

    /// <summary>
    /// Override the handle the resolver returns for <c>acacia_ffi</c>. Used by
    /// the test assembly to point P/Invoke calls at an explicitly-loaded
    /// <c>libacacia_runtime</c> dylib so <c>dotnet test</c> exercises the FFI
    /// end-to-end. When <paramref name="handle"/> is <see cref="IntPtr.Zero"/>
    /// the resolver falls back to <see cref="NativeLibrary.GetMainProgramHandle"/>.
    /// </summary>
    internal static void SetAcaciaFfiHandle(IntPtr handle)
    {
        EnsureInstalled();
        lock (Gate)
        {
            _acaciaFfiHandle = handle;
        }
    }

    /// <summary>Read the currently-installed override handle, or zero if none.</summary>
    internal static IntPtr GetAcaciaFfiHandle()
    {
        lock (Gate)
        {
            return _acaciaFfiHandle;
        }
    }

    // Looks up the absolute dylib path registered for a plugin via
    // `RegisterPluginLibrary`. Lets callers (e.g. `PluginError`) load the
    // plugin cdylib directly to read its thread-local error symbol without
    // going through the `[DllImport]` resolver.
    internal static bool TryGetPluginPath(string name, out string? path)
    {
        lock (Gate)
        {
            return PluginLibraryMap.TryGetValue(name, out path);
        }
    }

    private static IntPtr Resolve(string libraryName, DllImportSearchPath? searchPath)
    {
#if ACACIA_BROWSER
        return IntPtr.Zero;
#else
        // W7: network FFI ships as its own cdylib (`libacacia_net.so` /
        // `acacia_net.dll` / `libacacia_net.dylib`) so dotnet-test hosts can
        // load it by name without the runtime aggregate being present.
        // Try the file-on-disk path first; production-runtime hosts that link
        // the symbols into the runtime binary resolve through the main program
        // handle (see `acacia-runtime/Cargo.toml`).
        if (libraryName == "acacia_net")
        {
            if (NativeLibrary.TryLoad("acacia_net", typeof(NativeMethods).Assembly, searchPath, out IntPtr handle))
                return handle;
            return NativeLibrary.GetMainProgramHandle();
        }

        if (libraryName == "acacia_ffi")
        {
            // acacia_ffi resolution order (two independent test-scaffolding
            // overrides first, then production/host probing):
            //   0a. Explicit IntPtr override registered by NativeFfiFixture
            //       (nav integration suite loads `libacacia_runtime` and hands
            //       the handle to us directly).
            //   0b. PluginLibraryMap path registration (e.g. AcaciaFfiTestHost
            //       registering libacacia_runtime for the timeline live-engine
            //       tests) -- load the named cdylib by path.
            //   1. Main program handle when it already carries the FFI symbols
            //      (production runtime: libacacia_runtime statically links the
            //      full acacia_ffi bundle). The `_mainProgramHasFfi` probe uses
            //      `acacia_get_last_error` -- a primitive shipped by
            //      `acacia-scripting-core` that every runtime FFI bundle
            //      exports -- as the canary.
            //   2. `libacacia_net` cdylib fallback for non-runtime hosts (e.g.
            //      `dotnet test` running the NetworkingIntegrationTests subset);
            //      that cdylib statically links `acacia-scripting-core` and
            //      carries the network ABI.
            //   3. Main program handle as last resort (dlsym lookups miss).
            IntPtr overrideHandle;
            string? ffiPath;
            lock (Gate)
            {
                overrideHandle = _acaciaFfiHandle;
                PluginLibraryMap.TryGetValue(libraryName, out ffiPath);
            }
            if (overrideHandle != IntPtr.Zero)
                return overrideHandle;
            if (ffiPath is not null)
                return NativeLibrary.Load(ffiPath);

            if (_mainProgramHasFfi.Value)
                return NativeLibrary.GetMainProgramHandle();

            if (NativeLibrary.TryLoad("acacia_net", typeof(NativeMethods).Assembly, searchPath, out IntPtr netHandle))
                return netHandle;

            // Android: the engine FFI is exported by `libacacia_runtime.so`,
            // which the NativeActivity loads into an isolated linker namespace.
            // The managed scripts ship as a SEPARATE `.so`, so their P/Invokes
            // resolve through this callback rather than self-linkage (as on iOS,
            // where the FFI is statically linked into the main binary and the
            // `_mainProgramHasFfi` branch above wins). `GetMainProgramHandle()`
            // is `dlopen(NULL)` -> the `app_process` zygote, whose `dlsym`
            // cannot see the runtime library's symbols, and no `acacia_net`
            // cdylib ships on device. Resolve the runtime aggregate by soname:
            // `dlopen` returns the already-loaded instance with the full FFI
            // surface (entity, asset, audio, UI, networking, ...).
            if (NativeLibrary.TryLoad("acacia_runtime", typeof(NativeMethods).Assembly, searchPath, out IntPtr runtimeHandle))
                return runtimeHandle;

            return NativeLibrary.GetMainProgramHandle();
        }

        string? path;
        lock (Gate)
        {
            PluginLibraryMap.TryGetValue(libraryName, out path);
        }

        // RELEASE static linking: a plugin compiled as a staticlib is
        // force-linked into the host executable, so it is registered with the
        // `@main` token instead of a file path. Resolve it to the host
        // process, mirroring the `acacia_ffi` path above.
        if (path == "@main")
            return NativeLibrary.GetMainProgramHandle();

        return path == null ? IntPtr.Zero : NativeLibrary.Load(path);
#endif
    }
}
