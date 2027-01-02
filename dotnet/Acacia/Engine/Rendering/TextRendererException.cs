#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>The engine refused a value of a <see cref="TextRenderer"/>.</summary>
public sealed class TextRendererException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public TextRendererError Error { get; }

    internal TextRendererException(TextRendererError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native call failed with: a <see cref="TextRendererException"/> for a reason
    /// <see cref="TextRendererError"/> lists, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        byte error = NativeMethods.acacia_rendering_last_error();
        message = NativeErrors.Describe(message, status);
        if (error == NoError)
            throw new InvalidOperationException(message);
        throw new TextRendererException((TextRendererError)error, message);
    }
}
