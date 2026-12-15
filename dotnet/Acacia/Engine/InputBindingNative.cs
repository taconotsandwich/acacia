namespace Acacia.Engine;

internal static class InputBindingNative
{
    internal static void Require(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input binding operation failed", status));
    }
}
