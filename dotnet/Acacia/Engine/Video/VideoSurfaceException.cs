#nullable enable

namespace Acacia.Engine.Video;

/// <summary>A call on a <see cref="VideoSurface"/> was refused and changed nothing.</summary>
public sealed class VideoSurfaceException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public VideoSurfaceError Error { get; }

    private VideoSurfaceException(VideoSurfaceError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// Throw what a native video call failed with: a <see cref="VideoSurfaceException"/> for a surface the
    /// engine does not hold, else an <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Ok)
            return;
        message = NativeErrors.Describe(message, status);
        if (status == StatusCode.InvalidHandle)
            throw new VideoSurfaceException(VideoSurfaceError.UnknownSurface, message);
        throw new InvalidOperationException(message);
    }
}
