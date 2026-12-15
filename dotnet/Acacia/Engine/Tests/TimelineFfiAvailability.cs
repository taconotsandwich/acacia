namespace Acacia.Engine.Tests;

/// <summary>
/// Detects whether the <c>acacia_ffi</c> native library is loadable from the current process.
/// In a standalone <c>dotnet test</c> the host has no FFI symbols, so the live-engine timeline
/// tests may early-out in optional mode. They are exercised in full when the test runs inside a process
/// that hosts the engine (the cross-crate integration suite, the editor host, or a custom
/// runner that loads <c>acacia_ffi</c> before invoking xUnit).
/// </summary>
internal static class TimelineFfiAvailability
{
    public static bool IsAvailable => NativeFfiFixture.IsAvailable(
        "timeline",
        "acacia_transform3d_set_position");
}
