using Acacia.Engine.Rendering;

namespace Acacia.Engine.Persistence;

public sealed partial class SaveThumbnail
{
    /// <summary>
    /// Capture the next frame rendered to the screen as a thumbnail that fits
    /// <paramref name="maxWidth"/> by <paramref name="maxHeight"/>, its aspect kept. The await
    /// finishes on a later frame, once the capture is read back, and throws when the screen's
    /// frames cannot be captured. A cancelled token stops the awaiting code from resuming.
    /// </summary>
    [NoRustTwin("Rust scripts reach no screen capture to take a thumbnail from.")]
    public static AcaciaAwaitable<SaveThumbnail> CaptureAsync(
        int maxWidth,
        int maxHeight,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxWidth);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maxHeight);
        cancellationToken.ThrowIfCancellationRequested();
        ScreenCaptureRequest request = ScreenCapture.Request();
        var continuation = new PredicateValueContinuation<SaveThumbnail>(
            () => request.Done || request.HasError,
            () => Take(request, maxWidth, maxHeight)
        );
        ContinuationScheduler.Add(continuation.CreatePending(cancellationToken));
        return new AcaciaAwaitable<SaveThumbnail>(continuation);
    }

    private static SaveThumbnail Take(ScreenCaptureRequest request, int maxWidth, int maxHeight)
    {
        using (request)
        {
            if (!request.Done)
                throw new InvalidOperationException("The screen capture for a save thumbnail failed.");
            return Fit(request.Width, request.Height, request.GetPixels(), maxWidth, maxHeight);
        }
    }
}
