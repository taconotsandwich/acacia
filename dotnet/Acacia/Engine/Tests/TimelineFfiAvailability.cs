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
            // Probe for an export the timeline binders actually call: writing a position on
            // an entity. If this symbol is reachable, the Transform binder's write path is
            // walkable end-to-end.
            IntPtr handle = NativeLibrary.GetMainProgramHandle();
            return NativeLibrary.TryGetExport(handle, "acacia_entity_set_position", out _);
        }
        catch
        {
            return false;
        }
    }
}
