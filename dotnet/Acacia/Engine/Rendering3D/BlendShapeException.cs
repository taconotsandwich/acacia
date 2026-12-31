namespace Acacia.Engine.Rendering3D;

/// <summary>The engine refused a blend shape call and changed nothing.</summary>
public sealed class BlendShapeException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    /// <summary>Why the call was refused.</summary>
    public BlendShapeError Error { get; }

    private BlendShapeException(BlendShapeError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native blend shape call failed with: a <see cref="BlendShapeException"/> for a
    /// refused call, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw LastFailure(status);
    }

    /// <summary>The failure the last native blend shape call on this thread left behind.</summary>
    internal static InvalidOperationException LastFailure(StatusCode status) =>
        Failure(
            status,
            NativeMethods.acacia_skinned_mesh_renderer_blend_shape_last_error(),
            NativeErrors.TakeLastError()
        );

    /// <summary>
    /// The failure for a native status, the refusal byte the call left and the text it recorded. A
    /// refusal reads as the engine wrote it, so it reads the same as the Rust error.
    /// </summary>
    internal static InvalidOperationException Failure(StatusCode status, byte error, string? detail)
    {
        if (error == NoError)
            return new InvalidOperationException(
                NativeErrors.Describe("Native blend shape call failed", status, detail)
            );
        return new BlendShapeException(
            (BlendShapeError)error,
            string.IsNullOrEmpty(detail) ? $"Blend shape call refused: {(BlendShapeError)error}" : detail
        );
    }
}
