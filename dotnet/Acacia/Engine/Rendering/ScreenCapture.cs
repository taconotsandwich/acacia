#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Captures of the game's screen, read back to the CPU without waiting.
/// </summary>
public static class ScreenCapture
{
    /// <summary>
    /// Ask for a capture of the next frame rendered to the screen. Check
    /// <see cref="ScreenCaptureRequest.Done"/> on later frames, then read the
    /// pixels.
    /// </summary>
    public static ScreenCaptureRequest Request()
    {
        ulong handle;
        unsafe
        {
            var status = NativeMethods.acacia_screen_capture_request((nint)(&handle));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("failed to request a screen capture", status)
                );
        }
        return new ScreenCaptureRequest(handle, ownsHandle: true);
    }
}
