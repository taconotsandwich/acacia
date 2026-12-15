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
                throw new InvalidOperationException(NativeErrors.Describe("failed to request a screen capture", status));
        }
        return new ScreenCaptureRequest(handle, ownsHandle: true);
    }
}

/// <summary>
/// A screen capture in flight. Its pixels are RGBA8, four bytes a pixel, the
/// top row first.
/// </summary>
public sealed class ScreenCaptureRequest : IDisposable
{
    private ulong _handle;
    private bool _released;
    private readonly bool _ownsHandle;

    internal ScreenCaptureRequest(ulong handle, bool ownsHandle = false)
    {
        if (handle == 0)
            throw new ArgumentException("Screen capture handle must be non-zero.", nameof(handle));
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    /// <summary>Whether the capture has finished and its pixels can be read.</summary>
    public bool Done => !_released && PollStatus() == 1; // ReadbackStatus::Done

    /// <summary>
    /// Whether the capture failed, as it does when the screen's frames cannot
    /// be copied.
    /// </summary>
    public bool HasError => !_released && PollStatus() == 2; // ReadbackStatus::Error

    /// <summary>The width of the captured frame in pixels, known once a frame has taken the capture.</summary>
    public int Width => (int)Size().Width;

    /// <summary>The height of the captured frame in pixels, known once a frame has taken the capture.</summary>
    public int Height => (int)Size().Height;

    /// <summary>
    /// The captured pixels as a new array of <see cref="Width"/> x
    /// <see cref="Height"/> RGBA8 pixels, the top row first.
    /// </summary>
    public byte[] GetPixels()
    {
        ThrowIfReleased();
        if (!Done)
            throw new InvalidOperationException("Screen capture is not done yet.");
        var (width, height) = Size();
        return ReadPixels(width, height);
    }

    /// <summary>
    /// The captured frame as a new RGBA8 sRGB <see cref="RuntimeTexture"/>, uploaded
    /// to the GPU. The caller owns the texture.
    /// </summary>
    public RuntimeTexture ToTexture()
    {
        ThrowIfReleased();
        if (!Done)
            throw new InvalidOperationException("Screen capture is not done yet.");
        var (width, height) = Size();
        byte[] pixels = ReadPixels(width, height);
        var texture = new RuntimeTexture((int)width, (int)height, RuntimeTexture.TextureFormat.RGBA8Srgb);
        try
        {
            texture.SetPixels(pixels);
            texture.Apply(updateMipmaps: false);
        }
        catch
        {
            texture.Dispose();
            throw;
        }
        return texture;
    }

    /// <summary>Release the capture, freeing its pixels.</summary>
    public void Release()
    {
        if (!_released)
        {
            if (_ownsHandle)
                NativeMethods.acacia_screen_capture_release(_handle);
            _handle = 0;
            _released = true;
        }
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~ScreenCaptureRequest()
    {
        Release();
    }

    private byte[] ReadPixels(uint width, uint height)
    {
        int byteLength;
        try
        {
            byteLength = checked((int)((ulong)width * height * 4));
        }
        catch (OverflowException)
        {
            throw new InvalidOperationException($"A {width}x{height} screen capture does not fit in one array.");
        }
        byte[] pixels = new byte[byteLength];
        unsafe
        {
            fixed (byte* ptr = pixels)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_screen_capture_get_data(_handle, (nint)ptr, byteLength),
                    "failed to read screen capture pixels");
            }
        }
        return pixels;
    }

    private unsafe (uint Width, uint Height) Size()
    {
        ThrowIfReleased();
        uint width, height;
        ThrowIfFailed(
            NativeMethods.acacia_screen_capture_size(_handle, (nint)(&width), (nint)(&height)),
            "failed to read screen capture size");
        return (width, height);
    }

    private unsafe byte PollStatus()
    {
        byte status;
        ThrowIfFailed(
            NativeMethods.acacia_screen_capture_poll(_handle, (nint)(&status)),
            "failed to poll screen capture");
        return status;
    }

    private void ThrowIfReleased()
    {
        if (_released)
            throw new ObjectDisposedException(nameof(ScreenCaptureRequest));
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
