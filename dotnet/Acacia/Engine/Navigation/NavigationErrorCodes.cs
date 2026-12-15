#nullable enable

namespace Acacia.Engine.Navigation;

/// <summary>
/// Negative status codes returned by navigation FFI entry points.
/// Mirrors the constants in <c>crates/acacia-navigation-ffi/src/status.rs</c>.
/// </summary>
internal static class NavigationErrorCodes
{
    internal const int InvalidArg = -2;
    internal const int NoWorld = -3;
    internal const int InvalidHandle = -4;
}
