#nullable enable

namespace Acacia.Engine.Window;

/// <summary>A window or the cursor refused a call, which changed nothing.</summary>
public sealed class WindowException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public WindowError Error { get; }

    private WindowException(WindowError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native window call failed with: a <see cref="WindowException"/> for a reason
    /// <see cref="WindowError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw Create(NativeMethods.acacia_window_last_error(), NativeErrors.Describe(message, status));
    }

    /// <summary>What a native window call that returned no handle failed with.</summary>
    internal static InvalidOperationException LastFailure(string message) =>
        Create(NativeMethods.acacia_window_last_error(), NativeErrors.Describe(message));

    private static InvalidOperationException Create(byte error, string message) =>
        error == NoError ? new InvalidOperationException(message) : new WindowException((WindowError)error, message);
}
