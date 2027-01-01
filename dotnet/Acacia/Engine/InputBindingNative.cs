namespace Acacia.Engine;

internal static class InputBindingNative
{
    internal static void Require(StatusCode status) =>
        InputErrors.ThrowIfFailed("Input binding operation failed", status);
}
