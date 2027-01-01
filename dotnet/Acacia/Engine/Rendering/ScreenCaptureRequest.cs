#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// A screen capture in flight. Its pixels are RGBA8, four bytes a pixel, the
/// top row first.
/// </summary>
public sealed class ScreenCaptureRequest : IDisposable
{
    private ulong _handle;
    private int _released;
    private readonly bool _ownsHandle;

    internal ScreenCaptureRequest(ulong handle, bool ownsHandle = false)
    {
        if (handle == 0)
            throw new ArgumentException("Screen capture handle must be non-zero.", nameof(handle));
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    /// <summary>Whether the capture has finished and its pixels can be read.</summary>
    public bool Done => Volatile.Read(ref _released) == 0 && Poll().Done;

    /// <summary>
    /// Why the capture failed, or null when it has not. It is
    /// <see cref="ReadbackError.ScreenNotCopyable"/> when the screen's frames cannot be copied.
    /// </summary>
    public ReadbackError? Error => Volatile.Read(ref _released) == 0 ? Poll().Error : null;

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
        Poll().RequireDone("screen capture");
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
        Poll().RequireDone("screen capture");
        var (width, height) = Size();
        byte[] pixels = ReadPixels(width, height);
        RuntimeTexture? texture = null;
        try
        {
            texture = new RuntimeTexture((int)width, (int)height, TextureFormat.Rgba8UnormSrgb);
            texture.SetPixels(pixels);
            texture.Apply();
        }
        catch (Exception error) when (error is InvalidOperationException or ArgumentException)
        {
            texture?.Dispose();
            throw new ReadbackException(
                ReadbackError.TextureNotCreated,
                "The captured frame did not become a texture.",
                error
            );
        }
        return texture;
    }

    /// <summary>Release the capture, freeing its pixels.</summary>
    public void Release()
    {
        if (Interlocked.Exchange(ref _released, 1) == 0)
        {
            ulong handle = _handle;
            _handle = 0;
            if (_ownsHandle && handle != 0)
                NativeMethods.acacia_screen_capture_release(handle);
        }
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    ~ScreenCaptureRequest()
    {
        try
        {
            Release();
        }
        catch { }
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
            throw new ReadbackException(
                ReadbackError.UnsupportedSize,
                $"A {width}x{height} screen capture does not fit in one array."
            );
        }
        byte[] pixels = new byte[byteLength];
        unsafe
        {
            fixed (byte* ptr = pixels)
            {
                ReadbackException.ThrowIfFailed(
                    NativeMethods.acacia_screen_capture_get_data(_handle, (nint)ptr, byteLength),
                    "failed to read screen capture pixels"
                );
            }
        }
        return pixels;
    }

    private unsafe (uint Width, uint Height) Size()
    {
        ThrowIfReleased();
        uint width,
            height;
        ReadbackException.ThrowIfFailed(
            NativeMethods.acacia_screen_capture_size(_handle, (nint)(&width), (nint)(&height)),
            "failed to read screen capture size"
        );
        return (width, height);
    }

    private unsafe ReadbackState Poll()
    {
        byte status,
            error;
        ReadbackException.ThrowIfFailed(
            NativeMethods.acacia_screen_capture_poll(_handle, (nint)(&status), (nint)(&error)),
            "failed to poll screen capture"
        );
        return new ReadbackState(status, error);
    }

    private void ThrowIfReleased()
    {
        if (Volatile.Read(ref _released) != 0)
            throw new ObjectDisposedException(nameof(ScreenCaptureRequest));
    }
}
