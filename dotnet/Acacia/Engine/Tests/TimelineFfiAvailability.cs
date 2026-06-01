using System.Runtime.InteropServices;

namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the <c>acacia_ffi</c> native library is loadable from the current process.
/// In a standalone <c>dotnet test</c> the host has no FFI symbols, so the live-engine timeline
/// tests early-out gracefully. They are exercised in full when the test runs inside a process
/// that hosts the engine (the cross-crate integration suite, the editor host, or a custom
/// runner that loads <c>acacia_ffi</c> before invoking xUnit).
/// </summary>
internal static class TimelineFfiAvailability
{
    private static readonly Lazy<bool> Probe = new(DetectNativeAvailability);

    public static bool IsAvailable => Probe.Value;

    private static bool DetectNativeAvailability()
    {
        try
        {
            // Prefer the registered FFI library when the test host bootstrapped one (typical
            // dotnet test scenario where libacacia_runtime.dylib is on disk). Fall back to
            // the main program handle for statically-linked engine builds where the symbols
            // live in the host binary directly.
            if (AcaciaFfiTestHost.RegisteredPath is { } path
                && File.Exists(path))
            {
                IntPtr loaded = NativeLibrary.Load(path);
                if (loaded != IntPtr.Zero
                    && NativeLibrary.TryGetExport(loaded, "acacia_entity_set_position_3d", out _))
                {
                    return true;
                }
            }

            IntPtr handle = NativeLibrary.GetMainProgramHandle();
            return NativeLibrary.TryGetExport(handle, "acacia_entity_set_position_3d", out _);
        }
        catch
        {
            return false;
        }
    }
}
