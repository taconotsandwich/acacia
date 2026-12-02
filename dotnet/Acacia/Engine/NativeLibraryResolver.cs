using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal static class NativeLibraryResolver
{
    private const uint AcaciaFfiAbiV1 = 0xACAC1A01;
    private const string AcaciaFfiAbiV1Marker = "acacia_ffi_main_program_marker";
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate uint AcaciaFfiAbiV1Probe();

    private const uint AuthenticatedNetAbiV1 = 0x41434E31;
    private const string AuthenticatedNetAbiMarker = "acacia_net_authenticated_abi_v1";
    private static readonly string[] AuthenticatedNetAbiExports =
    [
        "acacia_net_message_type_id_from_path",
        "acacia_net_ecs_ir_message_type_id",
        "acacia_net_ecs_ir_set_session",
        "acacia_net_ecs_ir_peer_connected",
        "acacia_net_ecs_ir_peer_disconnected",
        "acacia_net_ecs_ir_disconnect_lease",
        "acacia_net_ecs_ir_disconnect_complete",
        "acacia_net_ecs_ir_push_inbound",
        "acacia_net_ecs_ir_outbound_next_len",
        "acacia_net_ecs_ir_outbound_lease",
        "acacia_net_ecs_ir_outbound_complete",
        "acacia_net_stop",
        "acacia_net_session_status",
        "acacia_net_session_stats",
        "acacia_net_managed_validator_revoke_v1",
        "acacia_net_authenticated_identity_v1",
        "acacia_net_server_start",
        "acacia_net_quic_connect_webpki_authenticated_v1",
        "acacia_net_quic_connect_custom_roots_authenticated_v1",
        "acacia_net_quic_connect_pinned_certificate_authenticated_v1",
        "acacia_net_quic_generate_local_development_identity",
        "acacia_net_disconnect",
        "acacia_net_connections",
        "acacia_net_register_send",
        "acacia_net_register_recv",
        "acacia_net_send_bytes",
        "acacia_net_broadcast_bytes",
        "acacia_net_inbox_len",
        "acacia_net_inbox_next_payload_len",
        "acacia_net_inbox_drain",
        "acacia_net_rpc_send",
        "acacia_net_local_client_id",
        "acacia_net_standalone_create",
        "acacia_net_standalone_create_quic_server_authenticated_v1",
        "acacia_net_standalone_tick",
        "acacia_net_standalone_destroy",
        "acacia_events_drain",
        "acacia_get_last_error",
        "acacia_clear_error",
    ];
    private const uint HttpAbiV1 = 0x41434831;
    private const string HttpAbiMarker = "acacia_http_server_abi_v1";
    private static readonly string[] HttpAbiExports =
    [
        "acacia_http_server_register_pump_callback",
        "acacia_http_server_register_route",
        "acacia_http_server_clear_routes",
        "acacia_http_server_start",
        "acacia_http_server_begin_stop",
        "acacia_http_server_report_fatal_error",
        "acacia_http_server_stop",
        "acacia_http_server_set_ready",
        "acacia_http_server_status",
        "acacia_http_server_bound_address",
        "acacia_http_server_stats",
        "acacia_http_server_request_probe",
        "acacia_http_server_request_copy",
        "acacia_http_server_aborted_drain",
        "acacia_http_server_complete",
        "acacia_get_last_error",
        "acacia_clear_error",
    ];
    private static readonly object Gate = new();
    private static readonly Dictionary<string, string> PluginLibraryMap = new(StringComparer.Ordinal);

    // Assemblies that already have the plugin `Resolve` callback installed.
    //
    // `NativeLibrary.SetDllImportResolver` is PER-ASSEMBLY: a resolver set on
    // assembly A does not cover a native import declared in assembly
    // B. It also throws if called twice for the same assembly, so we track the
    // set of installed assemblies and only register once each.
    private static readonly ConditionalWeakTable<System.Reflection.Assembly, object> InstalledResolvers = new();
    private static readonly object InstalledResolverMarker = new();
    private static IntPtr _acaciaFfiHandle;
    private static IntPtr _authenticatedNetAbiHandle;
    private static IntPtr _httpAbiHandle;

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
        IntPtr mainProgram = NativeLibrary.GetMainProgramHandle();
        if (!NativeLibrary.TryGetExport(mainProgram, AcaciaFfiAbiV1Marker, out IntPtr marker))
            return false;
        return Marshal.GetDelegateForFunctionPointer<AcaciaFfiAbiV1Probe>(marker)() == AcaciaFfiAbiV1;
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
    /// assembly, this MUST be called from EACH assembly that declares native imports
    /// against a native plugin -- the engine assembly's resolver does not cover imports
    /// in test or user game/script assemblies.
    /// User game/script assemblies install this resolver through a source-generated
    /// module initializer.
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
            if (InstalledResolvers.TryGetValue(assembly, out _))
                return;

            NativeLibrary.SetDllImportResolver(
                assembly,
                static (libraryName, importing, searchPath) =>
                {
                    // Before loading, so a refused import holds no reference to
                    // the library.
                    NativePluginSignatures.Verify(importing, libraryName);
                    return Resolve(libraryName, searchPath);
                });
            InstalledResolvers.Add(assembly, InstalledResolverMarker);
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
    }

    internal static void UnregisterPluginLibrary(string name)
    {
        lock (Gate)
        {
            PluginLibraryMap.Remove(name);
        }
    }

    /// <summary>The library carrying the engine's exports in this process.</summary>
    internal static IntPtr EngineLibraryHandle() => Resolve("acacia_ffi", null);

    /// <summary>
    /// Override the handle the resolver returns for <c>acacia_ffi</c>. Used by
    /// the test assembly to point P/Invoke calls at an explicitly-loaded
    /// <c>libacacia_runtime</c> dylib so <c>dotnet test</c> exercises the FFI
    /// end-to-end. When <paramref name="handle"/> is <see cref="IntPtr.Zero"/>
    /// the resolver uses its normal host resolution order.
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
    // `RegisterPluginLibrary`.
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
            return ResolveAuthenticatedNetLibrary(searchPath);

        if (libraryName == "acacia_http_server")
            return ResolveHttpLibrary(searchPath);

        if (libraryName == "acacia_ffi")
        {
            // acacia_ffi resolution order (two independent test-scaffolding
            // overrides first, then production/host probing):
            //   0a. Explicit IntPtr override registered by NativeFfiFixture
            //       (the integration suite loads `libacacia_runtime` and hands
            //       the handle to us directly).
            //   0b. PluginLibraryMap path registration (e.g. AcaciaFfiTestHost
            //       registering libacacia_runtime for the timeline live-engine
            //       tests) -- load the named cdylib by path.
            //   1. Main program handle when it already carries the FFI symbols
            //      (production runtime: libacacia_runtime statically links the
            //      full acacia_ffi bundle). The `_mainProgramHasFfi` probe uses
            //      the dedicated `acacia_ffi_main_program_marker` as the
            //      canary.
            //   2. Android runtime aggregate by soname.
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

        // An embedded plugin is linked into the host executable, so it is
        // registered with the `@main` token instead of a file path. Resolve it to
        // the host process, mirroring the `acacia_ffi` path above.
        if (path == "@main")
            return NativeLibrary.GetMainProgramHandle();

        return path == null ? IntPtr.Zero : NativeLibrary.Load(path);
#endif
    }

    internal static IntPtr GetAuthenticatedNetLibraryHandle() => ResolveAuthenticatedNetLibrary(null);

    private static IntPtr ResolveAuthenticatedNetLibrary(DllImportSearchPath? searchPath)
    {
        lock (Gate)
        {
            if (_authenticatedNetAbiHandle != IntPtr.Zero)
                return _authenticatedNetAbiHandle;
            _authenticatedNetAbiHandle = LoadAuthenticatedNetLibrary(searchPath);
            return _authenticatedNetAbiHandle;
        }
    }

    private static IntPtr LoadAuthenticatedNetLibrary(DllImportSearchPath? searchPath)
    {
        IntPtr mainProgram = NativeLibrary.GetMainProgramHandle();
        if (NativeLibrary.TryGetExport(mainProgram, AuthenticatedNetAbiMarker, out _))
        {
            ValidateAuthenticatedNetAbi(mainProgram);
            return mainProgram;
        }
        if (NativeLibrary.TryLoad(
                "acacia_net",
                typeof(NativeMethods).Assembly,
                searchPath,
                out IntPtr sidecar))
        {
            try
            {
                ValidateAuthenticatedNetAbi(sidecar);
                return sidecar;
            }
            catch
            {
                NativeLibrary.Free(sidecar);
                throw;
            }
        }

        if (NativeLibrary.TryLoad(
                "acacia_runtime",
                typeof(NativeMethods).Assembly,
                searchPath,
                out IntPtr runtime))
        {
            try
            {
                ValidateAuthenticatedNetAbi(runtime);
                return runtime;
            }
            catch
            {
                NativeLibrary.Free(runtime);
                throw;
            }
        }

        throw new DllNotFoundException(
            "Could not load an acacia_net library or runtime aggregate with authenticated network ABI v1.");
    }

    private static IntPtr ResolveHttpLibrary(DllImportSearchPath? searchPath)
    {
        lock (Gate)
        {
            if (_httpAbiHandle != IntPtr.Zero)
                return _httpAbiHandle;
            _httpAbiHandle = LoadHttpLibrary(searchPath);
            return _httpAbiHandle;
        }
    }

    private static IntPtr LoadHttpLibrary(DllImportSearchPath? searchPath)
    {
        IntPtr mainProgram = NativeLibrary.GetMainProgramHandle();
        if (NativeLibrary.TryGetExport(mainProgram, HttpAbiMarker, out _))
        {
            ValidateHttpAbi(mainProgram);
            return mainProgram;
        }
        if (!NativeLibrary.TryLoad(
                "acacia_http_server",
                typeof(NativeMethods).Assembly,
                searchPath,
                out IntPtr sidecar))
        {
            throw new DllNotFoundException(
                "Could not load an acacia_http_server library with HTTP server ABI v1.");
        }

        try
        {
            ValidateHttpAbi(sidecar);
            return sidecar;
        }
        catch
        {
            NativeLibrary.Free(sidecar);
            throw;
        }
    }

    internal static unsafe void ValidateHttpAbi(IntPtr handle)
    {
        if (handle == IntPtr.Zero
            || !NativeLibrary.TryGetExport(handle, HttpAbiMarker, out IntPtr marker))
        {
            throw new BadImageFormatException(
                "Loaded acacia_http_server library does not expose HTTP server ABI v1.");
        }

        uint version = ((delegate* unmanaged[Cdecl]<uint>)marker)();
        if (version != HttpAbiV1)
        {
            throw new BadImageFormatException(
                $"Loaded acacia_http_server library reported ABI 0x{version:X8}; "
                + $"expected 0x{HttpAbiV1:X8}.");
        }

        foreach (string export in HttpAbiExports)
        {
            if (!NativeLibrary.TryGetExport(handle, export, out _))
            {
                throw new BadImageFormatException(
                    $"Loaded acacia_http_server library is missing required ABI v1 export '{export}'.");
            }
        }
    }

    internal static unsafe void ValidateAuthenticatedNetAbi(IntPtr handle)
    {
        if (handle == IntPtr.Zero
            || !NativeLibrary.TryGetExport(handle, AuthenticatedNetAbiMarker, out IntPtr marker))
        {
            throw new BadImageFormatException(
                "Loaded acacia_net library does not expose authenticated network ABI v1.");
        }

        uint version = ((delegate* unmanaged[Cdecl]<uint>)marker)();
        if (version != AuthenticatedNetAbiV1)
        {
            throw new BadImageFormatException(
                $"Loaded acacia_net library reported ABI 0x{version:X8}; "
                + $"expected 0x{AuthenticatedNetAbiV1:X8}.");
        }

        foreach (string export in AuthenticatedNetAbiExports)
        {
            if (!NativeLibrary.TryGetExport(handle, export, out _))
            {
                throw new BadImageFormatException(
                    $"Loaded acacia_net library is missing required ABI v1 export '{export}'.");
            }
        }
    }
}
