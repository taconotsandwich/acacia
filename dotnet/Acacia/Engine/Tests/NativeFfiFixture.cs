using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Loads one deterministic <c>libacacia_runtime</c> candidate for managed
/// integration tests and retains the complete probe result for requirement
/// enforcement and diagnostics.
/// </summary>
internal static class NativeFfiFixture
{
    private static readonly INativeLibraryProbe NativeLibraryProbe = SystemNativeLibraryProbe.Instance;
    private static readonly Lazy<NativeFfiRuntimeState> Runtime = new(
        ProbeRuntime,
        LazyThreadSafetyMode.ExecutionAndPublication
    );

    internal static IntPtr LoadedHandle => Runtime.Value.Handle;

    internal static string? SelectedPath => Runtime.Value.SelectedPath;

    internal static NativeFfiProbeResult BootstrapProbe => Runtime.Value.Bootstrap;

    [ModuleInitializer]
    internal static void Init()
    {
        _ = Runtime.Value;
    }

    internal static bool IsAvailable(string capability, params string[] requiredExports) =>
        NativeFfiRequirement.Check(capability, () =>
            Runtime.Value.ProbeExports(capability, requiredExports, NativeLibraryProbe)
        );

    private static unsafe NativeFfiRuntimeState ProbeRuntime()
    {
        string? assemblyDirectory = Path.GetDirectoryName(typeof(NativeFfiFixture).Assembly.Location);
        if (string.IsNullOrEmpty(assemblyDirectory))
        {
            return new NativeFfiRuntimeState(
                IntPtr.Zero,
                null,
                NativeFfiProbeResult.Unavailable(
                    NativeFfiProbeFailure.ProbeFailed,
                    "runtime-bootstrap",
                    null,
                    [],
                    null,
                    "test assembly location has no directory"
                )
            );
        }

        NativeFfiRuntimeState state = NativeFfiRuntimeProbe.Probe(
            assemblyDirectory,
            PlatformLibraryFileName(),
            File.Exists,
            NativeLibraryProbe
        );
        if (!state.Bootstrap.IsAvailable)
            return state;

        try
        {
            NativeLibraryResolver.SetAcaciaFfiHandle(state.Handle);
        }
        catch (Exception error)
        {
            return new NativeFfiRuntimeState(
                IntPtr.Zero,
                state.SelectedPath,
                NativeFfiProbeResult.Unavailable(
                    NativeFfiProbeFailure.ProbeFailed,
                    "runtime-bootstrap",
                    state.SelectedPath,
                    state.Bootstrap.AttemptedPaths,
                    NativeFfiRuntimeProbe.BootstrapExport,
                    $"installing the acacia_ffi resolver handle threw: "
                        + $"{error.GetType().FullName}: {error.Message}"
                )
            );
        }

        // An engine host registers its packages' FFI hooks when it builds the
        // scripting plugin. This host loads the runtime without building an
        // app, so it runs that registration itself. A runtime built without
        // test fixtures, such as the network profile's, has no such export.
        // Call the loaded export directly: browser contract assemblies do
        // not install the acacia_ffi resolver.
        if (
            NativeLibraryProbe.TryGetExport(
                state.Handle,
                "acacia_test_package_ffi_register",
                out IntPtr registerPackageFfi
            )
        )
        {
            ((delegate* unmanaged[Cdecl]<void>)registerPackageFfi)();
        }

        return state;
    }

    private static string PlatformLibraryFileName()
    {
        if (RuntimeInformation.IsOSPlatform(OSPlatform.Windows))
            return "acacia_runtime.dll";
        if (RuntimeInformation.IsOSPlatform(OSPlatform.OSX))
            return "libacacia_runtime.dylib";
        return "libacacia_runtime.so";
    }
}
